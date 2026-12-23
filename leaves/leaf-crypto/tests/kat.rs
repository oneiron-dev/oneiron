// COPIED FROM crates/oneiron-crypto/tests/kat.rs @ fc850abbb26
//! Published known-answer vectors for every primitive the crate uses, run against the
//! exact pinned crates. Sources (with ACVP tgId/tcId) are recorded in
//! `tests/vectors/kat.json` next to each vector.

use aes_gcm::Aes256Gcm;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ed25519_dalek::Signer as _;
use hkdf::Hkdf;
use ml_kem::array::Array;
use ml_kem::{Decapsulate, DecapsulationKey1024, EncapsulationKey1024, KeyExport};
use serde_json::Value;
use sha2::Sha256;
use slh_dsa::Sha2_256s;

fn vectors() -> Value {
    serde_json::from_str(include_str!("vectors/kat.json")).expect("kat.json parses")
}

fn hex_field(v: &Value, name: &str, field: &str) -> Vec<u8> {
    hex::decode(v[name][field].as_str().expect("hex field")).expect("valid hex")
}

fn arr32(bytes: &[u8]) -> [u8; 32] {
    bytes.try_into().expect("32 bytes")
}

#[test]
fn x25519_rfc7748() {
    let v = vectors();
    for name in ["x25519_rfc7748_s5_2_a", "x25519_rfc7748_s5_2_b"] {
        let out = x25519_dalek::x25519(
            arr32(&hex_field(&v, name, "scalar")),
            arr32(&hex_field(&v, name, "u")),
        );
        assert_eq!(out.to_vec(), hex_field(&v, name, "out"), "{name}");
    }
    let n = "x25519_rfc7748_s6_1";
    let alice = x25519_dalek::StaticSecret::from(arr32(&hex_field(&v, n, "alice_priv")));
    let bob = x25519_dalek::StaticSecret::from(arr32(&hex_field(&v, n, "bob_priv")));
    let alice_pub = x25519_dalek::PublicKey::from(&alice);
    let bob_pub = x25519_dalek::PublicKey::from(&bob);
    assert_eq!(alice_pub.as_bytes().to_vec(), hex_field(&v, n, "alice_pub"));
    assert_eq!(bob_pub.as_bytes().to_vec(), hex_field(&v, n, "bob_pub"));
    assert_eq!(
        alice.diffie_hellman(&bob_pub).as_bytes().to_vec(),
        hex_field(&v, n, "shared")
    );
    assert_eq!(
        bob.diffie_hellman(&alice_pub).as_bytes().to_vec(),
        hex_field(&v, n, "shared")
    );
}

#[test]
fn hkdf_sha256_rfc5869() {
    let v = vectors();
    for name in [
        "hkdf_sha256_rfc5869_a1",
        "hkdf_sha256_rfc5869_a2",
        "hkdf_sha256_rfc5869_a3",
    ] {
        let salt = hex_field(&v, name, "salt");
        let ikm = hex_field(&v, name, "ikm");
        let (prk, hk) = Hkdf::<Sha256>::extract(Some(&salt), &ikm);
        assert_eq!(prk.to_vec(), hex_field(&v, name, "prk"), "{name} prk");
        let mut okm = vec![0u8; usize::try_from(v[name]["l"].as_u64().expect("l")).expect("usize")];
        hk.expand(&hex_field(&v, name, "info"), &mut okm)
            .expect("expand");
        assert_eq!(okm, hex_field(&v, name, "okm"), "{name} okm");
    }
}

#[test]
fn argon2id_rfc9106() {
    use argon2::{Algorithm, Argon2, AssociatedData, ParamsBuilder, Version};
    let v = vectors();
    let n = "argon2id_rfc9106_s5_3";
    let ad = hex_field(&v, n, "ad");
    let secret = hex_field(&v, n, "secret");
    let params = ParamsBuilder::new()
        .m_cost(32)
        .t_cost(3)
        .p_cost(4)
        .data(AssociatedData::new(&ad).expect("ad"))
        .output_len(32)
        .build()
        .expect("params");
    let argon = Argon2::new_with_secret(&secret, Algorithm::Argon2id, Version::V0x13, params)
        .expect("argon2");
    let mut tag = [0u8; 32];
    argon
        .hash_password_into(
            &hex_field(&v, n, "password"),
            &hex_field(&v, n, "salt"),
            &mut tag,
        )
        .expect("hash");
    assert_eq!(tag.to_vec(), hex_field(&v, n, "tag"));
}

#[test]
fn xchacha20poly1305_draft_irtf_cfrg_xchacha_03() {
    let v = vectors();
    let n = "xchacha20poly1305_draft03_a3_1";
    let cipher = XChaCha20Poly1305::new_from_slice(&hex_field(&v, n, "key")).expect("key");
    let nonce = XNonce::try_from(hex_field(&v, n, "iv").as_slice()).expect("nonce");
    let aad = hex_field(&v, n, "aad");
    let mut expected = hex_field(&v, n, "ciphertext");
    expected.extend(hex_field(&v, n, "tag"));
    let pt = hex_field(&v, n, "plaintext");
    let ct = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: &pt,
                aad: &aad,
            },
        )
        .expect("encrypt");
    assert_eq!(ct, expected);
    assert_eq!(
        cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: &ct,
                    aad: &aad
                }
            )
            .expect("decrypt"),
        pt
    );
}

#[test]
fn aes256gcm_wycheproof() {
    let v = vectors();
    for name in ["aes256gcm_wycheproof_91", "aes256gcm_wycheproof_101"] {
        let cipher = Aes256Gcm::new_from_slice(&hex_field(&v, name, "key")).expect("key");
        let nonce =
            aes_gcm::aead::Nonce::<Aes256Gcm>::try_from(hex_field(&v, name, "iv").as_slice())
                .expect("nonce");
        let aad = hex_field(&v, name, "aad");
        let pt = hex_field(&v, name, "plaintext");
        let mut expected = hex_field(&v, name, "ciphertext");
        expected.extend(hex_field(&v, name, "tag"));
        let ct = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: &pt,
                    aad: &aad,
                },
            )
            .expect("encrypt");
        assert_eq!(ct, expected, "{name}");
        assert_eq!(
            cipher
                .decrypt(
                    &nonce,
                    Payload {
                        msg: &ct,
                        aad: &aad
                    }
                )
                .expect("decrypt"),
            pt
        );
    }
}

#[test]
fn ed25519_rfc8032() {
    let v = vectors();
    for name in [
        "ed25519_rfc8032_test1",
        "ed25519_rfc8032_test2",
        "ed25519_rfc8032_test3",
    ] {
        let key = ed25519_dalek::SigningKey::from_bytes(&arr32(&hex_field(&v, name, "secret_key")));
        assert_eq!(
            key.verifying_key().to_bytes().to_vec(),
            hex_field(&v, name, "public_key"),
            "{name}"
        );
        let msg = hex_field(&v, name, "message");
        let sig = key.sign(&msg);
        assert_eq!(
            sig.to_bytes().to_vec(),
            hex_field(&v, name, "signature"),
            "{name}"
        );
        key.verifying_key()
            .verify_strict(&msg, &sig)
            .expect("verifies");
    }
}

#[test]
fn mlkem1024_acvp_keygen_encap_decap() {
    let v = vectors();
    let mut seed = hex_field(&v, "mlkem1024_keygen", "d");
    seed.extend(hex_field(&v, "mlkem1024_keygen", "z"));
    let dk = DecapsulationKey1024::from_seed(Array::try_from(seed.as_slice()).expect("seed"));
    assert_eq!(
        dk.encapsulation_key().to_bytes().to_vec(),
        hex_field(&v, "mlkem1024_keygen", "ek")
    );

    let ek_bytes = hex_field(&v, "mlkem1024_encap", "ek");
    let ek = EncapsulationKey1024::new(&Array::try_from(ek_bytes.as_slice()).expect("ek"))
        .expect("valid ek");
    let m = Array::try_from(hex_field(&v, "mlkem1024_encap", "m").as_slice()).expect("m");
    let (c, k) = ek.encapsulate_deterministic(&m);
    assert_eq!(c.to_vec(), hex_field(&v, "mlkem1024_encap", "c"));
    assert_eq!(k.to_vec(), hex_field(&v, "mlkem1024_encap", "k"));

    let dk_bytes = hex_field(&v, "mlkem1024_decap", "dk");
    #[allow(
        deprecated,
        reason = "ACVP decapsulation vectors carry the expanded key form"
    )]
    let dk =
        DecapsulationKey1024::from_expanded(&Array::try_from(dk_bytes.as_slice()).expect("dk"))
            .expect("valid dk");
    let c =
        ml_kem::ml_kem_1024::Ciphertext::try_from(hex_field(&v, "mlkem1024_decap", "c").as_slice())
            .expect("c");
    assert_eq!(
        dk.decapsulate(&c).to_vec(),
        hex_field(&v, "mlkem1024_decap", "k")
    );
}

#[test]
fn slhdsa_sha2_256s_acvp_keygen() {
    let v = vectors();
    let n = "slhdsa_sha2_256s_keygen";
    let key = slh_dsa::SigningKey::<Sha2_256s>::slh_keygen_internal(
        &hex_field(&v, n, "skSeed"),
        &hex_field(&v, n, "skPrf"),
        &hex_field(&v, n, "pkSeed"),
    );
    assert_eq!(key.to_vec(), hex_field(&v, n, "sk"));
    let vk: &slh_dsa::VerifyingKey<Sha2_256s> = key.as_ref();
    assert_eq!(vk.to_vec(), hex_field(&v, n, "pk"));
}

#[test]
fn slhdsa_sha2_256s_acvp_sigver_and_siggen() {
    let v = vectors();
    let n = "slhdsa_sha2_256s_sigver";
    let vk = slh_dsa::VerifyingKey::<Sha2_256s>::try_from(hex_field(&v, n, "pk").as_slice())
        .expect("pk");
    let sig = slh_dsa::Signature::<Sha2_256s>::try_from(hex_field(&v, n, "signature").as_slice())
        .expect("sig");
    let mut msg = hex_field(&v, n, "message");
    let ctx = hex_field(&v, n, "context");
    vk.try_verify_with_context(&msg, &ctx, &sig)
        .expect("published signature verifies");
    msg[0] ^= 1;
    assert!(
        vk.try_verify_with_context(&msg, &ctx, &sig).is_err(),
        "a changed message must not verify"
    );

    let n = "slhdsa_sha2_256s_siggen";
    let sk =
        slh_dsa::SigningKey::<Sha2_256s>::try_from(hex_field(&v, n, "sk").as_slice()).expect("sk");
    let sig = sk
        .try_sign_with_context(
            &hex_field(&v, n, "message"),
            &hex_field(&v, n, "context"),
            None,
        )
        .expect("sign");
    assert_eq!(sig.to_vec(), hex_field(&v, n, "signature"));
}

/// ML-DSA-87 SigGen and SigVer (FIPS 204, external interface, pure) against NIST's ACVP
/// vectors, as the SLH-DSA ones stand: from the published expanded key the deterministic
/// signer and the hedged signer (with the prompt's randomness) give the published
/// signature, with the empty context the leaf signs under and with a context; the verifier
/// gives each published verdict, a refusal among them.
#[test]
fn mldsa87_acvp_siggen_and_sigver() {
    use ml_dsa::{B32, ExpandedSigningKey, MlDsa87, Signature, VerifyingKey};
    let v = vectors();
    for mode in ["deterministic", "hedged"] {
        for case in ["empty_context", "context"] {
            let n = &format!("mldsa87_acvp_siggen_{mode}_{case}");
            #[expect(deprecated, reason = "ACVP signing vectors carry the expanded key form")]
            let sk = ExpandedSigningKey::<MlDsa87>::from_expanded(
                &Array::try_from(hex_field(&v, n, "sk").as_slice()).expect("sk"),
            );
            let (msg, ctx) = (hex_field(&v, n, "message"), hex_field(&v, n, "context"));
            let sig = match mode {
                "deterministic" => sk.sign_deterministic(&msg, &ctx).expect("sign"),
                _ => {
                    let rnd = B32::try_from(hex_field(&v, n, "rnd").as_slice()).expect("rnd");
                    sk.sign_internal(&[&[0, ctx.len() as u8], &ctx, &msg], &rnd)
                }
            };
            assert_eq!(sig.encode().to_vec(), hex_field(&v, n, "signature"), "{n}");
        }
    }
    for case in ["empty_context", "context", "refused"] {
        let n = &format!("mldsa87_acvp_sigver_{case}");
        let vk = VerifyingKey::<MlDsa87>::decode(
            &Array::try_from(hex_field(&v, n, "pk").as_slice()).expect("pk"),
        );
        let sig = Signature::<MlDsa87>::try_from(hex_field(&v, n, "signature").as_slice());
        let verified = sig.is_ok_and(|sig| {
            vk.verify_with_context(&hex_field(&v, n, "message"), &hex_field(&v, n, "context"), &sig)
        });
        let expected = v[n.as_str()]["testPassed"].as_str().expect("a verdict") == "True";
        assert_eq!(verified, expected, "{n}");
    }
}

/// Byte equality across both ML-DSA-87 catalogue providers (`ml-dsa` 0.1.2 and `fastpq`):
/// keys from 32-byte seeds, deterministic and hedged signatures with fixed randomness, all
/// seven NIST ACVP vectors (C-39), and cross-verification in both directions.
#[test]
fn mldsa87_two_providers_byte_equality_acvp_and_cross_verify() {
    use leaf_crypto::{
        MLDSA87_PUBLIC_KEY_LEN, MLDSA87_SECRET_KEY_LEN, MlDsa87ProviderId, SigningKey,
        mldsa87_provider, mldsa87_providers,
    };

    let entries = mldsa87_providers();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].id, MlDsa87ProviderId::RustCrypto);
    assert_eq!(entries[1].id, MlDsa87ProviderId::FastPq);
    assert_eq!(MlDsa87ProviderId::DEFAULT, MlDsa87ProviderId::FastPq);

    let first = mldsa87_provider(MlDsa87ProviderId::RustCrypto);
    let second = mldsa87_provider(MlDsa87ProviderId::FastPq);
    first.self_test().expect("first provider KAT");
    second.self_test().expect("second provider KAT");

    // Seed keygen byte equality (including the LAMPS vector) and fixed-randomness signing.
    let v = vectors();
    let lamps_seed = arr32(&hex_field(&v, "mldsa87_keygen_lamps", "seed"));
    let lamps_pk = hex_field(&v, "mldsa87_keygen_lamps", "pk");
    for (i, seed) in [lamps_seed, [0x42u8; 32], [0xa5u8; 32]].into_iter().enumerate() {
        let (pk1, sk1) = first.keygen_from_seed(&seed).expect("first keygen");
        let (pk2, sk2) = second.keygen_from_seed(&seed).expect("second keygen");
        assert_eq!(pk1, pk2, "pk mismatch on seed {i}");
        assert_eq!(*sk1, *sk2, "sk mismatch on seed {i}");
        if i == 0 {
            assert_eq!(pk2.as_slice(), lamps_pk.as_slice(), "lamps pk");
        }
        let sk_first = SigningKey::mldsa87_from_seed_with(MlDsa87ProviderId::RustCrypto, &seed);
        let sk_second = SigningKey::mldsa87_from_seed_with(MlDsa87ProviderId::FastPq, &seed);
        assert_eq!(sk_first.verifying_key().to_bytes(), pk1);
        assert_eq!(sk_second.verifying_key().to_bytes(), pk2);

        for (msg, ctx, rnd) in [
            (b"".as_slice(), b"".as_slice(), [0u8; 32]),
            (b"hello engine receipt".as_slice(), b"".as_slice(), [0x5au8; 32]),
            (b"context-bound message".as_slice(), b"engine-ctx".as_slice(), [0x11u8; 32]),
        ] {
            let sig1 = first.sign_with_sk(&sk1, msg, ctx, &rnd).expect("first sign");
            let sig2 = second.sign_with_sk(&sk2, msg, ctx, &rnd).expect("second sign");
            assert_eq!(sig1, sig2, "signature bytes must match across providers");
            assert!(first.verify(&pk2, msg, ctx, &sig2), "first verifies second");
            assert!(second.verify(&pk1, msg, ctx, &sig1), "second verifies first");
            let mut bad = sig2;
            bad[100] ^= 0x80;
            assert!(!first.verify(&pk1, msg, ctx, &bad));
            assert!(!second.verify(&pk2, msg, ctx, &bad));
        }
    }

    // All 7 NIST ACVP vectors (C-39) on the second provider (`fastpq`), matching `ml-dsa` 0.1.2.
    for mode in ["deterministic", "hedged"] {
        for case in ["empty_context", "context"] {
            let n = &format!("mldsa87_acvp_siggen_{mode}_{case}");
            let sk: [u8; MLDSA87_SECRET_KEY_LEN] = hex_field(&v, n, "sk").try_into().expect("sk");
            let (msg, ctx) = (hex_field(&v, n, "message"), hex_field(&v, n, "context"));
            let rnd = match mode {
                "deterministic" => [0u8; 32],
                _ => arr32(&hex_field(&v, n, "rnd")),
            };
            let sig1 = first.sign_with_sk(&sk, &msg, &ctx, &rnd).expect("first");
            let sig2 = second.sign_with_sk(&sk, &msg, &ctx, &rnd).expect("second");
            let expected = hex_field(&v, n, "signature");
            assert_eq!(sig1.as_slice(), expected.as_slice(), "{n} first");
            assert_eq!(sig2.as_slice(), expected.as_slice(), "{n} second");
        }
    }
    for case in ["empty_context", "context", "refused"] {
        let n = &format!("mldsa87_acvp_sigver_{case}");
        let pk: [u8; MLDSA87_PUBLIC_KEY_LEN] = hex_field(&v, n, "pk").try_into().expect("pk");
        let sig = hex_field(&v, n, "signature");
        let (msg, ctx) = (hex_field(&v, n, "message"), hex_field(&v, n, "context"));
        let expected = v[n.as_str()]["testPassed"].as_str().expect("verdict") == "True";
        assert_eq!(first.verify(&pk, &msg, &ctx, &sig), expected, "{n} first");
        assert_eq!(second.verify(&pk, &msg, &ctx, &sig), expected, "{n} second");
    }
}

/// Forces every one of the four compiled targets (`portable`, `avx2`, `zen`, `apple`) that this
/// machine's processor supports and asserts byte-for-byte equality with `ml-dsa` 0.1.2 on seed
/// keygen, encoded and prepared signing/verification, and ACVP vectors. Also verifies the five
/// excluded targets (`avx512`, `avx512y`, `neon`, `sha3`, `v2`) are not compiled in, fall back to
/// portable C on direct calls, and are refused for prepared keys.
#[test]
fn mldsa87_per_target_force_and_excluded_targets() {
    use leaf_crypto::{
        FASTPQ_EXCLUDED_TARGETS, FastPqTarget, MLDSA87_PUBLIC_KEY_LEN, MLDSA87_SECRET_KEY_LEN,
        MlDsa87ProviderId, fastpq_check_excluded_target, fastpq_keygen_for_target,
        fastpq_prepared_roundtrip_for_target, fastpq_raw_target_compiled,
        fastpq_raw_target_supported, fastpq_sign_for_target, fastpq_verify_for_target,
        mldsa87_provider,
    };

    let first = mldsa87_provider(MlDsa87ProviderId::RustCrypto);
    let seed = [0x37u8; 32];
    let msg = b"per-target force check message";
    let ctx = b"target-ctx";
    let rnd = [0x9cu8; 32];
    let (ref_pk, ref_sk) = first.keygen_from_seed(&seed).expect("first keygen");
    let ref_sig = first.sign_with_sk(&ref_sk, msg, ctx, &rnd).expect("first sign");
    let ref_sig_empty = first.sign_with_sk(&ref_sk, msg, &[], &rnd).expect("first sign empty");

    let v = vectors();
    let acvp_sk: [u8; MLDSA87_SECRET_KEY_LEN] =
        hex_field(&v, "mldsa87_acvp_siggen_hedged_context", "sk")
            .try_into()
            .expect("sk");
    let acvp_msg = hex_field(&v, "mldsa87_acvp_siggen_hedged_context", "message");
    let acvp_ctx = hex_field(&v, "mldsa87_acvp_siggen_hedged_context", "context");
    let acvp_rnd = arr32(&hex_field(&v, "mldsa87_acvp_siggen_hedged_context", "rnd"));
    let acvp_sig = hex_field(&v, "mldsa87_acvp_siggen_hedged_context", "signature");
    let ver_pk: [u8; MLDSA87_PUBLIC_KEY_LEN] =
        hex_field(&v, "mldsa87_acvp_sigver_context", "pk").try_into().expect("pk");
    let ver_sig = hex_field(&v, "mldsa87_acvp_sigver_context", "signature");
    let ver_msg = hex_field(&v, "mldsa87_acvp_sigver_context", "message");
    let ver_ctx = hex_field(&v, "mldsa87_acvp_sigver_context", "context");

    let mut tested = Vec::new();
    for target in FastPqTarget::ALL {
        if !target.is_supported_here() {
            continue;
        }
        assert!(target.is_compiled(), "supported target {} must be compiled", target.name());
        tested.push(target);

        let (pk, sk) = fastpq_keygen_for_target(target, &seed).expect("target keygen");
        assert_eq!(pk, ref_pk, "{}: pk mismatch", target.name());
        assert_eq!(*sk, *ref_sk, "{}: sk mismatch", target.name());

        let sig = fastpq_sign_for_target(target, &sk, msg, ctx, &rnd).expect("target sign");
        assert_eq!(sig, ref_sig, "{}: sig mismatch", target.name());
        assert!(fastpq_verify_for_target(target, &pk, msg, ctx, &sig), "{}: verify", target.name());

        let (prep_pk, prep_sig, prep_ok) =
            fastpq_prepared_roundtrip_for_target(target, &seed, msg, ctx, &rnd)
                .expect("target prepared roundtrip");
        assert_eq!(prep_pk, ref_pk, "{}: prepared pk mismatch", target.name());
        assert_eq!(prep_sig, ref_sig, "{}: prepared sig mismatch", target.name());
        assert!(prep_ok, "{}: prepared verify failed", target.name());

        let got_acvp = fastpq_sign_for_target(target, &acvp_sk, &acvp_msg, &acvp_ctx, &acvp_rnd)
            .expect("target acvp sign");
        assert_eq!(got_acvp.as_slice(), acvp_sig.as_slice(), "{}: acvp sig", target.name());
        assert!(
            fastpq_verify_for_target(target, &ver_pk, &ver_msg, &ver_ctx, &ver_sig),
            "{}: acvp verify",
            target.name()
        );
    }
    eprintln!(
        "mldsa87 per-target force verified: detected={}, tested={:?}",
        FastPqTarget::detected().name(),
        tested.iter().map(|t| t.name()).collect::<Vec<_>>()
    );
    assert!(tested.contains(&FastPqTarget::Portable), "portable must always run");
    assert!(tested.contains(&FastPqTarget::detected()), "detected target must run");

    for (name, id) in FASTPQ_EXCLUDED_TARGETS {
        assert!(
            !fastpq_raw_target_compiled(id),
            "excluded target {name} ({id}) must not be compiled"
        );
        assert!(
            !fastpq_raw_target_supported(id),
            "excluded target {name} ({id}) must not be supported"
        );
        let (pk, sig, stamped_portable, forged_refused) =
            fastpq_check_excluded_target(id, &seed, msg, &rnd).expect("excluded target check");
        assert_eq!(pk, ref_pk, "excluded target {name}: portable fallback pk mismatch");
        assert_eq!(sig, ref_sig_empty, "excluded target {name}: portable fallback sig mismatch");
        assert!(stamped_portable, "excluded target {name}: prepared keys must stamp portable");
        assert!(forged_refused, "excluded target {name}: forged prepared keys must be refused");
    }
}

/// Startup KAT names the serving target (`zen`, `avx2`, `apple`, or `portable`); a simulated KAT
/// failure falls back to the first provider (`ml-dsa` 0.1.2) and tells the failure by name.
#[test]
fn mldsa87_startup_kat_names_target_and_falls_back_on_failure() {
    use leaf_crypto::{
        FastPqTarget, MLDSA87_FIRST_PROVIDER_TARGET, MlDsa87ProviderId, activate_mldsa87_provider,
        activate_mldsa87_provider_with_kat, active_mldsa87_provider, mldsa87_startup_status,
    };

    struct RestoreDefault;
    impl Drop for RestoreDefault {
        fn drop(&mut self) {
            let _ = activate_mldsa87_provider(MlDsa87ProviderId::DEFAULT);
        }
    }
    let _restore = RestoreDefault;

    let startup = mldsa87_startup_status();
    assert_eq!(startup.requested, MlDsa87ProviderId::FastPq);
    assert_eq!(startup.serving, MlDsa87ProviderId::FastPq);
    assert_eq!(startup.target, FastPqTarget::detected().name());
    assert!(["zen", "avx2", "apple", "portable"].contains(&startup.target));
    assert_eq!(startup.fallback_reason, None);
    assert!(startup.summary().contains(startup.target));

    let failed = activate_mldsa87_provider_with_kat(MlDsa87ProviderId::FastPq, |id| {
        assert_eq!(id, MlDsa87ProviderId::FastPq);
        Err("simulated kat vector mismatch".to_string())
    });
    assert_eq!(failed.requested, MlDsa87ProviderId::FastPq);
    assert_eq!(failed.serving, MlDsa87ProviderId::RustCrypto);
    assert_eq!(failed.target, MLDSA87_FIRST_PROVIDER_TARGET);
    assert_eq!(active_mldsa87_provider(), MlDsa87ProviderId::RustCrypto);
    let reason = failed.fallback_reason.as_deref().expect("fallback reason named");
    assert!(reason.contains("fastpq"), "{reason}");
    assert!(reason.contains(FastPqTarget::detected().name()), "{reason}");
    assert!(reason.contains("simulated kat vector mismatch"), "{reason}");
    assert!(failed.summary().contains("fallback="));

    let restored = activate_mldsa87_provider(MlDsa87ProviderId::FastPq);
    assert_eq!(restored.serving, MlDsa87ProviderId::FastPq);
    assert_eq!(restored.target, FastPqTarget::detected().name());
    assert_eq!(active_mldsa87_provider(), MlDsa87ProviderId::FastPq);
}

/// Malformed keys, signatures, contexts, and wrong-length buffers pass through the second
/// provider's verify cleanly and are rejected without faults.
#[test]
fn mldsa87_second_provider_rejects_malformed_and_wrong_length_inputs() {
    use leaf_crypto::{
        MLDSA87_PUBLIC_KEY_LEN, MLDSA87_SIGNATURE_LEN, MlDsa87ProviderId, SuiteId, VerifyingKey,
        mldsa87_provider,
    };

    let second = mldsa87_provider(MlDsa87ProviderId::FastPq);
    let (pk, sk) = second.keygen_from_seed(&[0x77u8; 32]).expect("keygen");
    let msg = b"malformed verify test message";
    let sig = second.sign_with_sk(&sk, msg, &[], &[0u8; 32]).expect("sign");
    assert!(second.verify(&pk, msg, &[], &sig));

    for bad_pk_len in [0, 1, 32, MLDSA87_PUBLIC_KEY_LEN - 1, MLDSA87_PUBLIC_KEY_LEN + 1, 4096] {
        let bytes = vec![0x55u8; bad_pk_len];
        assert!(VerifyingKey::from_bytes(SuiteId::SIG_MLDSA87_V1, &bytes).is_err());
    }
    for bad_sig_len in [0, 1, 64, MLDSA87_SIGNATURE_LEN - 1, MLDSA87_SIGNATURE_LEN + 1, 8192] {
        let bytes = vec![0x33u8; bad_sig_len];
        assert!(!second.verify(&pk, msg, &[], &bytes));
    }
    // Context longer than FIPS 204 max (255 bytes).
    assert!(!second.verify(&pk, msg, &[0x41u8; 256], &sig));
    // All-zero and all-0xff keys and signatures.
    assert!(!second.verify(&[0u8; MLDSA87_PUBLIC_KEY_LEN], msg, &[], &sig));
    assert!(!second.verify(&[0xffu8; MLDSA87_PUBLIC_KEY_LEN], msg, &[], &sig));
    assert!(!second.verify(&pk, msg, &[], &[0u8; MLDSA87_SIGNATURE_LEN]));
    assert!(!second.verify(&pk, msg, &[], &[0xffu8; MLDSA87_SIGNATURE_LEN]));

    // Flipped bytes across c_tilde, z, and hint encodings (including invalid hint bounds/order).
    for offset in [0, 31, 63, 64, 500, 2000, 4543, 4544, 4618, 4619, 4626] {
        let mut flipped = sig;
        flipped[offset] ^= 0xff;
        assert!(!second.verify(&pk, msg, &[], &flipped), "flipped offset {offset}");
    }
    let mut bad_hints = sig;
    bad_hints[MLDSA87_SIGNATURE_LEN - 1] = 250; // omega+k count > omega (75)
    assert!(!second.verify(&pk, msg, &[], &bad_hints));
    let mut flipped_pk = pk;
    flipped_pk[0] ^= 1;
    assert!(!second.verify(&flipped_pk, msg, &[], &sig));
    assert!(!second.verify(&pk, b"", &[], &sig));
}
