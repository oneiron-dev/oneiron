//! Known-answer vectors for the pinned primitives. Sources and ACVP case
//! numbers are recorded alongside the bytes in tests/vectors/kat.json.

use aes_gcm::Aes256Gcm;
use chacha20poly1305::XChaCha20Poly1305;
use chacha20poly1305::aead::{Aead, KeyInit, Nonce, Payload};
use ed25519_dalek::Signer as _;
use hkdf::Hkdf;
use leaf_crypto::{
    FastPqTarget, MlDsa87ProviderId,
    MlDsa87ProviderId::{FastPq, RustCrypto},
    mldsa87_provider, mldsa87_providers,
};
use ml_kem::array::Array;
use ml_kem::{Decapsulate, DecapsulationKey1024, EncapsulationKey1024, KeyExport};
use serde_json::Value;
use sha2::Sha256;
use slh_dsa::Sha2_256s;
use std::sync::LazyLock;

static VECTORS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("vectors/kat.json")).expect("kat.json"));

struct Vector<'a>(&'a str);

impl Vector<'_> {
    fn bytes(&self, field: &str) -> Vec<u8> {
        let text = VECTORS[self.0][field].as_str().expect(field);
        hex::decode(text).expect(field)
    }

    fn array<const N: usize>(&self, field: &str) -> [u8; N] {
        self.bytes(field).try_into().expect(field)
    }

    fn signature(&self) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        (
            self.bytes("message"),
            self.bytes("context"),
            self.bytes("signature"),
        )
    }
}

#[test]
fn x25519_rfc7748() {
    use x25519_dalek::{PublicKey, StaticSecret, x25519};
    for name in ["x25519_rfc7748_s5_2_a", "x25519_rfc7748_s5_2_b"] {
        let v = Vector(name);
        assert_eq!(
            x25519(v.array("scalar"), v.array("u")),
            v.array::<32>("out"),
            "{name}"
        );
    }
    let v = Vector("x25519_rfc7748_s6_1");
    let alice = StaticSecret::from(v.array::<32>("alice_priv"));
    let bob = StaticSecret::from(v.array::<32>("bob_priv"));
    let (a, b) = (PublicKey::from(&alice), PublicKey::from(&bob));
    assert_eq!(a.to_bytes(), v.array::<32>("alice_pub"));
    assert_eq!(b.to_bytes(), v.array::<32>("bob_pub"));
    let shared = v.array::<32>("shared");
    assert_eq!(alice.diffie_hellman(&b).as_bytes(), &shared);
    assert_eq!(bob.diffie_hellman(&a).as_bytes(), &shared);
}

#[test]
fn hkdf_sha256_rfc5869() {
    for name in [
        "hkdf_sha256_rfc5869_a1",
        "hkdf_sha256_rfc5869_a2",
        "hkdf_sha256_rfc5869_a3",
    ] {
        let v = Vector(name);
        let (prk, hk) = Hkdf::<Sha256>::extract(Some(&v.bytes("salt")), &v.bytes("ikm"));
        assert_eq!(prk.as_slice(), v.bytes("prk"), "{name} prk");
        let len = VECTORS[name]["l"].as_u64().expect("l");
        let mut okm = vec![0; usize::try_from(len).expect("length")];
        hk.expand(&v.bytes("info"), &mut okm).expect("expand");
        assert_eq!(okm, v.bytes("okm"), "{name} okm");
    }
}

#[test]
fn argon2id_rfc9106() {
    use argon2::{Algorithm, Argon2, AssociatedData, ParamsBuilder, Version};
    let v = Vector("argon2id_rfc9106_s5_3");
    let secret = v.bytes("secret");
    let params = ParamsBuilder::new()
        .m_cost(32)
        .t_cost(3)
        .p_cost(4)
        .data(AssociatedData::new(&v.bytes("ad")).expect("ad"))
        .output_len(32)
        .build()
        .expect("params");
    let argon = Argon2::new_with_secret(&secret, Algorithm::Argon2id, Version::V0x13, params)
        .expect("argon2");
    let mut tag = [0; 32];
    argon
        .hash_password_into(&v.bytes("password"), &v.bytes("salt"), &mut tag)
        .expect("hash");
    assert_eq!(tag, v.array::<32>("tag"));
}

fn check_aead<A: Aead + KeyInit>(name: &str) {
    let v = Vector(name);
    let cipher = A::new_from_slice(&v.bytes("key")).expect("key");
    let nonce = Nonce::<A>::try_from(v.bytes("iv").as_slice()).expect("nonce");
    let aad = &v.bytes("aad");
    let plaintext = v.bytes("plaintext");
    let mut expected = v.bytes("ciphertext");
    expected.extend(v.bytes("tag"));
    let encrypted = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: &plaintext,
                aad,
            },
        )
        .expect(name);
    assert_eq!(encrypted, expected, "{name}");
    let opened = cipher
        .decrypt(
            &nonce,
            Payload {
                msg: &encrypted,
                aad,
            },
        )
        .expect(name);
    assert_eq!(opened, plaintext, "{name}");
}

#[test]
fn xchacha20poly1305_draft_irtf_cfrg_xchacha_03() {
    check_aead::<XChaCha20Poly1305>("xchacha20poly1305_draft03_a3_1");
}

#[test]
fn aes256gcm_wycheproof() {
    for name in ["aes256gcm_wycheproof_91", "aes256gcm_wycheproof_101"] {
        check_aead::<Aes256Gcm>(name);
    }
}

#[test]
fn ed25519_rfc8032() {
    for name in [
        "ed25519_rfc8032_test1",
        "ed25519_rfc8032_test2",
        "ed25519_rfc8032_test3",
    ] {
        let v = Vector(name);
        let key = ed25519_dalek::SigningKey::from_bytes(&v.array("secret_key"));
        assert_eq!(
            key.verifying_key().to_bytes(),
            v.array::<32>("public_key"),
            "{name}"
        );
        let msg = v.bytes("message");
        let sig = key.sign(&msg);
        assert_eq!(sig.to_bytes(), v.array::<64>("signature"), "{name}");
        key.verifying_key().verify_strict(&msg, &sig).expect(name);
    }
}

#[test]
fn mlkem1024_acvp_keygen_encap_decap() {
    let v = Vector("mlkem1024_keygen");
    let seed = [v.bytes("d"), v.bytes("z")].concat();
    let dk = DecapsulationKey1024::from_seed(Array::try_from(seed.as_slice()).expect("seed"));
    assert_eq!(dk.encapsulation_key().to_bytes().as_slice(), v.bytes("ek"));

    let v = Vector("mlkem1024_encap");
    let bytes = Array::try_from(v.bytes("ek").as_slice()).expect("ek");
    let ek = EncapsulationKey1024::new(&bytes).expect("valid ek");
    let m = Array::try_from(v.bytes("m").as_slice()).expect("m");
    let (c, k) = ek.encapsulate_deterministic(&m);
    assert_eq!(c.as_slice(), v.bytes("c"));
    assert_eq!(k.as_slice(), v.bytes("k"));

    let v = Vector("mlkem1024_decap");
    let bytes = Array::try_from(v.bytes("dk").as_slice()).expect("dk");
    #[allow(
        deprecated,
        reason = "ACVP decapsulation vectors carry the expanded key form"
    )]
    let dk = DecapsulationKey1024::from_expanded(&bytes).expect("valid dk");
    let c = ml_kem::ml_kem_1024::Ciphertext::try_from(v.bytes("c").as_slice()).expect("c");
    assert_eq!(dk.decapsulate(&c).as_slice(), v.bytes("k"));
}

#[test]
fn slhdsa_sha2_256s_acvp_keygen() {
    let v = Vector("slhdsa_sha2_256s_keygen");
    let key = slh_dsa::SigningKey::<Sha2_256s>::slh_keygen_internal(
        &v.bytes("skSeed"),
        &v.bytes("skPrf"),
        &v.bytes("pkSeed"),
    );
    assert_eq!(key.to_vec(), v.bytes("sk"));
    let vk: &slh_dsa::VerifyingKey<Sha2_256s> = key.as_ref();
    assert_eq!(vk.to_vec(), v.bytes("pk"));
}

#[test]
fn slhdsa_sha2_256s_acvp_sigver_and_siggen() {
    use slh_dsa::{Signature, SigningKey, VerifyingKey};
    let v = Vector("slhdsa_sha2_256s_sigver");
    let (mut msg, ctx, signature) = v.signature();
    let vk = VerifyingKey::<Sha2_256s>::try_from(v.bytes("pk").as_slice()).expect("pk");
    let sig = Signature::<Sha2_256s>::try_from(signature.as_slice()).expect("sig");
    vk.try_verify_with_context(&msg, &ctx, &sig)
        .expect("published signature verifies");
    msg[0] ^= 1;
    assert!(vk.try_verify_with_context(&msg, &ctx, &sig).is_err());

    let v = Vector("slhdsa_sha2_256s_siggen");
    let sk = SigningKey::<Sha2_256s>::try_from(v.bytes("sk").as_slice()).expect("sk");
    let (msg, ctx, signature) = v.signature();
    let sig = sk.try_sign_with_context(&msg, &ctx, None).expect("sign");
    assert_eq!(sig.to_vec(), signature);
}

#[test]
fn mldsa87_acvp_siggen_and_sigver() {
    use ml_dsa::{B32, ExpandedSigningKey, MlDsa87, Signature, VerifyingKey};

    // Check the pinned primitive and both catalogue providers against each
    // published result independently, including the refused signatures.
    for mode in ["deterministic", "hedged"] {
        for case in ["empty_context", "context"] {
            let name = &format!("mldsa87_acvp_siggen_{mode}_{case}");
            let v = Vector(name);
            let (msg, ctx, expected) = v.signature();
            let key = v.array("sk");
            let rnd = if mode == "hedged" {
                v.array("rnd")
            } else {
                [0; 32]
            };
            #[expect(
                deprecated,
                reason = "ACVP signing vectors carry the expanded key form"
            )]
            let sk = ExpandedSigningKey::<MlDsa87>::from_expanded(
                &Array::try_from(key.as_slice()).expect("sk"),
            );
            let sig = if mode == "deterministic" {
                sk.sign_deterministic(&msg, &ctx).expect(name)
            } else {
                sk.sign_internal(&[&[0, ctx.len() as u8], &ctx, &msg], &B32::from(rnd))
            };
            assert_eq!(sig.encode().as_slice(), expected, "{name}");
            for provider in mldsa87_providers() {
                let sig = provider.sign_with_sk(&key, &msg, &ctx, &rnd).expect(name);
                assert_eq!(sig.as_slice(), expected, "{name} {:?}", provider.id);
            }
        }
    }
    for case in ["empty_context", "context", "refused"] {
        let name = &format!("mldsa87_acvp_sigver_{case}");
        let v = Vector(name);
        let pk = v.array("pk");
        let (msg, ctx, signature) = v.signature();
        let expected = VECTORS[name.as_str()]["testPassed"]
            .as_str()
            .expect("verdict")
            == "True";
        let vk = VerifyingKey::<MlDsa87>::decode(&Array::try_from(pk.as_slice()).expect("pk"));
        let sig = Signature::<MlDsa87>::try_from(signature.as_slice());
        let verified = sig.is_ok_and(|sig| vk.verify_with_context(&msg, &ctx, &sig));
        assert_eq!(verified, expected, "{name}");
        for provider in mldsa87_providers() {
            assert_eq!(
                provider.verify(&pk, &msg, &ctx, &signature),
                expected,
                "{name} {:?}",
                provider.id
            );
        }
    }
}

#[test]
fn mldsa87_two_providers_byte_equality_and_cross_verify() {
    use leaf_crypto::SigningKey;
    let entries = mldsa87_providers();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].id, RustCrypto);
    assert_eq!(entries[1].id, FastPq);
    assert_eq!(MlDsa87ProviderId::DEFAULT, FastPq);
    let first = mldsa87_provider(RustCrypto);
    let second = mldsa87_provider(FastPq);
    first.self_test().expect("first provider KAT");
    second.self_test().expect("second provider KAT");

    let lamps = Vector("mldsa87_keygen_lamps");
    let lamps_seed = lamps.array("seed");
    for (i, seed) in [lamps_seed, [0x42; 32], [0xa5; 32]].into_iter().enumerate() {
        let (pk1, sk1) = first.keygen_from_seed(&seed).expect("first keygen");
        let (pk2, sk2) = second.keygen_from_seed(&seed).expect("second keygen");
        assert_eq!(pk1, pk2, "pk mismatch on seed {i}");
        assert_eq!(*sk1, *sk2, "sk mismatch on seed {i}");
        if i == 0 {
            assert_eq!(pk2.as_slice(), lamps.bytes("pk"), "lamps pk");
        }
        for (provider, pk) in [(RustCrypto, &pk1), (FastPq, &pk2)] {
            let key = SigningKey::mldsa87_from_seed_with(provider, &seed);
            assert_eq!(key.verifying_key().to_bytes(), pk.as_slice());
        }
        for (msg, ctx, rnd) in [
            (&b""[..], &b""[..], [0; 32]),
            (b"hello engine receipt", b"", [0x5a; 32]),
            (b"context-bound message", b"engine-ctx", [0x11; 32]),
        ] {
            let sig1 = first
                .sign_with_sk(&sk1, msg, ctx, &rnd)
                .expect("first sign");
            let sig2 = second
                .sign_with_sk(&sk2, msg, ctx, &rnd)
                .expect("second sign");
            assert_eq!(sig1, sig2, "signature bytes must match across providers");
            assert!(first.verify(&pk2, msg, ctx, &sig2), "first verifies second");
            assert!(
                second.verify(&pk1, msg, ctx, &sig1),
                "second verifies first"
            );
            let mut bad = sig2;
            bad[100] ^= 0x80;
            assert!(!first.verify(&pk1, msg, ctx, &bad));
            assert!(!second.verify(&pk2, msg, ctx, &bad));
        }
    }
}

#[test]
fn mldsa87_per_target_force_and_excluded_targets() {
    use leaf_crypto::{
        FASTPQ_EXCLUDED_TARGETS, fastpq_check_excluded_target, fastpq_keygen_for_target,
        fastpq_prepared_roundtrip_for_target, fastpq_raw_target_compiled,
        fastpq_raw_target_supported, fastpq_sign_for_target, fastpq_verify_for_target,
    };

    let first = mldsa87_provider(RustCrypto);
    let seed = [0x37u8; 32];
    let msg = b"per-target force check message";
    let ctx = b"target-ctx";
    let rnd = [0x9cu8; 32];
    let (ref_pk, ref_sk) = first.keygen_from_seed(&seed).expect("first keygen");
    let ref_sig = first
        .sign_with_sk(&ref_sk, msg, ctx, &rnd)
        .expect("first sign");
    let ref_sig_empty = first
        .sign_with_sk(&ref_sk, msg, &[], &rnd)
        .expect("first sign empty");

    let acvp = Vector("mldsa87_acvp_siggen_hedged_context");
    let (acvp_msg, acvp_ctx, acvp_sig) = acvp.signature();
    let (acvp_sk, acvp_rnd) = (acvp.array("sk"), acvp.array("rnd"));
    let verify = Vector("mldsa87_acvp_sigver_context");
    let (ver_msg, ver_ctx, ver_sig) = verify.signature();
    let ver_pk = verify.array("pk");

    let tested: Vec<_> = FastPqTarget::ALL
        .into_iter()
        .filter(|target| target.is_supported_here())
        .collect();
    assert!(tested.contains(&FastPqTarget::Portable));
    assert!(tested.contains(&FastPqTarget::detected()));
    for target in tested {
        let name = target.name();
        assert!(target.is_compiled(), "{name}");

        let (pk, sk) = fastpq_keygen_for_target(target, &seed).expect("target keygen");
        assert_eq!(pk, ref_pk, "{name}: pk");
        assert_eq!(*sk, *ref_sk, "{name}: sk");

        let sig = fastpq_sign_for_target(target, &sk, msg, ctx, &rnd).expect("target sign");
        assert_eq!(sig, ref_sig, "{name}: signature");
        assert!(
            fastpq_verify_for_target(target, &pk, msg, ctx, &sig),
            "{name}: verify"
        );

        let (prep_pk, prep_sig, prep_ok) =
            fastpq_prepared_roundtrip_for_target(target, &seed, msg, ctx, &rnd)
                .expect("target prepared roundtrip");
        assert_eq!(prep_pk, ref_pk, "{name}: prepared pk");
        assert_eq!(prep_sig, ref_sig, "{name}: prepared sig");
        assert!(prep_ok, "{name}: prepared verify");

        let got_acvp = fastpq_sign_for_target(target, &acvp_sk, &acvp_msg, &acvp_ctx, &acvp_rnd)
            .expect("target acvp sign");
        assert_eq!(got_acvp.as_slice(), acvp_sig.as_slice(), "{name}: acvp sig");
        assert!(
            fastpq_verify_for_target(target, &ver_pk, &ver_msg, &ver_ctx, &ver_sig),
            "{name}: acvp verify"
        );
    }
    for (name, id) in FASTPQ_EXCLUDED_TARGETS {
        assert!(!fastpq_raw_target_compiled(id), "{name} compiled");
        assert!(!fastpq_raw_target_supported(id), "{name} supported");
        let (pk, sig, portable, refused) =
            fastpq_check_excluded_target(id, &seed, msg, &rnd).expect(name);
        assert_eq!(pk, ref_pk, "{name} portable fallback pk");
        assert_eq!(sig, ref_sig_empty, "{name} portable fallback sig");
        assert!(portable, "{name} prepared keys must stamp portable");
        assert!(refused, "{name} forged prepared keys must be refused");
    }
}

#[test]
fn mldsa87_startup_kat_names_target_and_falls_back_on_failure() {
    use leaf_crypto::{
        MLDSA87_FIRST_PROVIDER_TARGET, activate_mldsa87_provider,
        activate_mldsa87_provider_with_kat, active_mldsa87_provider, mldsa87_startup_status,
    };

    struct RestoreDefault;
    impl Drop for RestoreDefault {
        fn drop(&mut self) {
            activate_mldsa87_provider(MlDsa87ProviderId::DEFAULT);
        }
    }
    let _restore = RestoreDefault;

    let startup = mldsa87_startup_status();
    assert_eq!(startup.requested, FastPq);
    assert_eq!(startup.serving, FastPq);
    assert_eq!(startup.target, FastPqTarget::detected().name());
    assert!(["zen", "avx2", "apple", "portable"].contains(&startup.target));
    assert_eq!(startup.fallback_reason, None);
    assert!(startup.summary().contains(startup.target));

    let failed = activate_mldsa87_provider_with_kat(FastPq, |id| {
        assert_eq!(id, FastPq);
        Err("simulated kat vector mismatch".to_string())
    });
    assert_eq!(failed.requested, FastPq);
    assert_eq!(failed.serving, RustCrypto);
    assert_eq!(failed.target, MLDSA87_FIRST_PROVIDER_TARGET);
    assert_eq!(active_mldsa87_provider(), RustCrypto);
    let reason = failed
        .fallback_reason
        .as_deref()
        .expect("fallback reason named");
    assert!(reason.contains("fastpq"), "{reason}");
    assert!(reason.contains(FastPqTarget::detected().name()), "{reason}");
    assert!(reason.contains("simulated kat vector mismatch"), "{reason}");
    assert!(failed.summary().contains("fallback="));

    let restored = activate_mldsa87_provider(FastPq);
    assert_eq!(restored.serving, FastPq);
    assert_eq!(restored.target, FastPqTarget::detected().name());
    assert_eq!(active_mldsa87_provider(), FastPq);
}

#[test]
fn mldsa87_second_provider_rejects_malformed_and_wrong_length_inputs() {
    use leaf_crypto::{
        MLDSA87_PUBLIC_KEY_LEN as PK, MLDSA87_SIGNATURE_LEN as SIG, SuiteId, VerifyingKey,
    };

    let second = mldsa87_provider(FastPq);
    let (pk, sk) = second.keygen_from_seed(&[0x77u8; 32]).expect("keygen");
    let msg = b"malformed verify test message";
    let sig = second
        .sign_with_sk(&sk, msg, &[], &[0u8; 32])
        .expect("sign");
    assert!(second.verify(&pk, msg, &[], &sig));

    for bad_pk_len in [0, 1, 32, PK - 1, PK + 1, 4096] {
        let bytes = vec![0x55u8; bad_pk_len];
        assert!(VerifyingKey::from_bytes(SuiteId::SIG_MLDSA87_V1, &bytes).is_err());
    }
    for bad_sig_len in [0, 1, 64, SIG - 1, SIG + 1, 8192] {
        let bytes = vec![0x33u8; bad_sig_len];
        assert!(!second.verify(&pk, msg, &[], &bytes));
    }
    // Context longer than FIPS 204 max (255 bytes).
    assert!(!second.verify(&pk, msg, &[0x41u8; 256], &sig));
    for byte in [0, 0xff] {
        assert!(!second.verify(&[byte; PK], msg, &[], &sig));
        assert!(!second.verify(&pk, msg, &[], &[byte; SIG]));
    }

    // Flipped bytes across c_tilde, z, and hint encodings (including invalid hint bounds/order).
    for offset in [0, 31, 63, 64, 500, 2000, 4543, 4544, 4618, 4619, 4626] {
        let mut flipped = sig;
        flipped[offset] ^= 0xff;
        assert!(
            !second.verify(&pk, msg, &[], &flipped),
            "flipped offset {offset}"
        );
    }
    let mut bad_hints = sig;
    bad_hints[SIG - 1] = 250; // omega+k count > omega (75)
    assert!(!second.verify(&pk, msg, &[], &bad_hints));
    let mut flipped_pk = pk;
    flipped_pk[0] ^= 1;
    assert!(!second.verify(&flipped_pk, msg, &[], &sig));
    assert!(!second.verify(&pk, b"", &[], &sig));
}
