//! The declaration checked alone, and the pure parts' properties.
use crate::*;
use core_pack::{CORE, put_together, validate};
use core_pack_api::decls::setting::SetBy;
use core_pack_api::{Declaration, Version};

#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_it_uses_resolves() {
    let d = declaration();
    validate(&d).expect("the declaration validates");
    put_together(&Declaration::new(CORE, Version::new(0, 0, 1)), &[d.clone()]).expect("it joins the core's own declaration");
    assert_eq!(d.pin(), declaration().pin());
    let names: Vec<_> = d.verbs.iter().map(|verb| verb.name.clone()).collect();
    assert!(d.words.role_presets.iter().flat_map(|preset| &preset.powers).all(|power| names.contains(power)));
}

#[test]
fn the_declaration_asks_no_grant_for_the_pack_beyond_the_entry_powers_of_the_port_it_fills() {
    let d = declaration();
    let entries: Vec<_> = d.verbs.iter().filter(|verb| verb.fills.is_some()).map(|verb| verb.name.clone()).collect();
    assert_eq!(entries, verbs::ENTRIES.to_vec(), "one entry per operation, in the port's order");
    assert_eq!(d.grant_asked.powers.iter().cloned().collect::<Vec<_>>(), { let mut sorted = entries.clone(); sorted.sort(); sorted });
    assert_eq!(d.ports_filled, vec![port::SEAL]);
    assert!(d.ports_offered.is_empty() && d.hears.is_empty() && d.jobs.is_empty());
}

#[test]
fn the_declaration_offers_only_the_setting_the_body_reads_the_default_identity_and_it_is_risky() {
    let declared: Vec<_> = declaration().keys.iter().map(|key| (key.name.clone(), key.set_by == SetBy::Risky)).collect();
    assert_eq!(declared, vec![(keys::IDENTITY_DEFAULT, true)], "guide part 3: a key is offered only where code reads it");
}

#[test]
fn the_declaration_holds_one_write_the_identity_set_and_no_role_preset_gives_it() {
    let d = declaration();
    let writes: Vec<_> = d.verbs.iter().filter(|verb| verb.is_write()).map(|verb| verb.name.clone()).collect();
    assert_eq!(writes, vec![verbs::IDENTITY_SET]);
    assert!(d.words.role_presets.iter().all(|preset| !preset.powers.contains(&verbs::IDENTITY_SET)));
}

#[test]
fn the_ports_request_and_answer_encode_byte_for_byte_as_esign_publishes_them() {
    // `esign`'s NAMES of 02:38 (commit 59b8c44b), "ONE REQUEST AND ONE ANSWER AS BYTES": a copy of the forms that
    // differs by one field or one variant's place would not give these bytes.
    use crate::seal_port::*;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::hex;
    let request = SealRequest {
        operation: Id::from_stored(&[1; 33]).unwrap(),
        profile: SealProfile::BaselineT,
        original: b"%PDF".to_vec(),
        fields: vec![SealField { id: "f".to_string(), geometry: FieldGeometry { page: 1, x_percent: 10.0, y_percent: 20.0, width_percent: 30.0, height_percent: 5.0 }, meta: FieldMeta::Text { max_bytes: 64 }, value: SealValue::Text("Ann".to_string()) }],
        evidence_lines: vec!["0 100 drafted".to_string()],
        chain_head: [7; 32],
    };
    assert_eq!(hex::encode(&postcard::to_allocvec(&request).unwrap()), "2101010101010101010101010101010101010101010101010101010101010101010101042550444601016601000000000000244000000000000034400000000000003e40000000000000144005400003416e6e010d302031303020647261667465640707070707070707070707070707070707070707070707070707070707070707");
    let degraded = vec![SealDegrade { requested: SealProfile::BaselineT, achieved: SealProfile::BaselineB, reason: SealDegradeReason::TimestampUnavailable }];
    let self_verify = Verdict { verdict: SealVerdict::Passed, reasons: Vec::new(), achieved: Some(SealProfile::BaselineB), self_verify_ok: true, report: Vec::new(), active_content: ActiveContent { javascript: false, launch: false } };
    let answer = SealAnswer::Sealed(Sealed { bytes: b"%PDF+".to_vec(), requested: SealProfile::BaselineT, achieved: SealProfile::BaselineB, degraded, self_verify });
    assert_eq!(hex::encode(&postcard::to_allocvec(&answer).unwrap()), "0005255044462b0100010100000000010001000000");
}

mod pure {
    use crate::level::{allowed_by_services, cap_of, planned, without_time};
    use crate::levels;
    use crate::origins::{Hop, Method, after_redirect, listed};
    use crate::seal_port::{SealDegradeReason, SealProfile};
    use proptest::prelude::*;
    use url::Url;

    fn profile() -> impl Strategy<Value = SealProfile> {
        prop_oneof![Just(SealProfile::BaselineB), Just(SealProfile::BaselineT), Just(SealProfile::BaselineLt), Just(SealProfile::BaselineLta)]
    }

    fn level() -> impl Strategy<Value = core_pack_api::base::register::Name> {
        prop_oneof![Just(levels::HIGHEST), Just(levels::BASELINE_B), Just(levels::BASELINE_T), Just(levels::BASELINE_LT)]
    }

    #[test]
    fn the_old_rule_plain_with_no_time_stamp_service_trusted_time_with_one_revocation_proofs_with_origins_too() {
        assert_eq!(allowed_by_services(false, false), SealProfile::BaselineB);
        assert_eq!(allowed_by_services(false, true), SealProfile::BaselineB);
        assert_eq!(allowed_by_services(true, false), SealProfile::BaselineT);
        assert_eq!(allowed_by_services(true, true), SealProfile::BaselineLt);
    }

    proptest! {
        #[test]
        fn a_seal_is_never_planned_above_the_level_asked_the_services_or_the_setting(requested in profile(), level in level(), tsa: bool, revocation: bool) {
            let (achieved, degraded) = planned(requested, &level, tsa, revocation);
            prop_assert!(achieved <= requested && achieved <= allowed_by_services(tsa, revocation) && achieved <= cap_of(&level));
            // Lowered says why, once per level skipped; not lowered says nothing.
            prop_assert_eq!(degraded.is_empty(), achieved == requested);
            prop_assert!(degraded.iter().all(|degrade| degrade.requested == requested && degrade.achieved == achieved));
            prop_assert_eq!(degraded.iter().any(|degrade| degrade.reason == SealDegradeReason::TimestampUnavailable), requested >= SealProfile::BaselineT && achieved < SealProfile::BaselineT);
        }

        #[test]
        fn when_every_time_stamp_service_fails_the_seal_is_plain_and_says_its_time_was_unavailable(requested in profile()) {
            let (achieved, degraded) = without_time(requested);
            prop_assert_eq!(achieved, SealProfile::BaselineB);
            prop_assert_eq!(degraded.first().map(|degrade| degrade.reason), (requested > SealProfile::BaselineB).then_some(SealDegradeReason::TimestampUnavailable));
        }

        #[test]
        fn an_origin_is_listed_only_by_the_same_scheme_host_and_port_never_by_its_path(path in "[a-z0-9/]{0,12}", query in "[a-z0-9=]{0,8}", port in 1u16..65535) {
            let origins = vec![Url::parse("https://ca.example.test").unwrap()];
            let url = |text: String| Url::parse(&text).unwrap();
            let same = url(format!("https://ca.example.test/{path}?{query}"));
            prop_assert!(listed(&origins, &same));
            let at_port = url(format!("https://ca.example.test:{port}/{path}"));
            prop_assert_eq!(listed(&origins, &at_port), port == 443);
            for other in [format!("http://ca.example.test/{path}"), format!("https://sub.ca.example.test/{path}"), format!("ftp://ca.example.test/{path}")] {
                let other = url(other);
                prop_assert!(!listed(&origins, &other));
            }
        }

        #[test]
        fn every_hop_of_a_redirect_is_checked_again_and_a_post_moved_by_301_302_303_goes_on_as_a_get(status in 300u16..309, post: bool, listed_host: bool) {
            let origins = vec![Url::parse("https://ca.example.test").unwrap()];
            let from = Url::parse("https://ca.example.test/ocsp").unwrap();
            let host = if listed_host { "ca.example.test" } else { "inner.example.test" };
            let method = if post { Method::Post } else { Method::Get };
            let location = format!("https://{host}/next");
            match after_redirect(&origins, &from, method, status, &location) {
                Hop::Refused => prop_assert!(!listed_host),
                Hop::Next { url, method: next } => {
                    prop_assert!(listed_host && url.as_str() == "https://ca.example.test/next");
                    prop_assert_eq!(next == Method::Get, !post || matches!(status, 301 | 302 | 303));
                }
            }
        }
    }

    #[test]
    fn a_relative_location_stays_at_its_origin_and_an_unreadable_one_is_not_followed() {
        let origins = vec![Url::parse("https://ca.example.test").unwrap()];
        let from = Url::parse("https://ca.example.test/a/ocsp").unwrap();
        assert_eq!(after_redirect(&origins, &from, Method::Get, 302, "../crl"), Hop::Next { url: Url::parse("https://ca.example.test/crl").unwrap(), method: Method::Get });
        assert_eq!(after_redirect(&origins, &from, Method::Get, 302, "http://[::1"), Hop::Refused);
        assert_eq!(after_redirect(&origins, &from, Method::Get, 302, "//127.0.0.1/"), Hop::Refused);
    }
}

mod binding {
    use crate::binding::{Binding, Revision, SignAsk, Signer, expected_attributes, hole};
    use cms::cert::{CertificateChoices, IssuerAndSerialNumber};
    use cms::content_info::{CmsVersion, ContentInfo};
    use cms::signed_data::{CertificateSet, EncapsulatedContentInfo, SignedAttributes, SignedData, SignerIdentifier, SignerInfo, SignerInfos};
    use const_oid::ObjectIdentifier;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::hex;
    use core_pack_api::base::register::Refusal;
    use der::asn1::{Any, BitString, OctetString, SetOfVec, UtcTime};
    use der::{Decode, Encode};
    use proptest::prelude::*;
    use sha2::{Digest, Sha256};
    use std::str::FromStr;
    use std::time::Duration;
    use x509_cert::spki::{AlgorithmIdentifierOwned, SubjectPublicKeyInfoOwned};
    use x509_cert::time::{Time, Validity};

    const TEST: Purpose = Purpose::new("seal.unit_test");
    const FROZEN: &[u8] = b"%PDF-1.7 stand-in frozen bytes";

    fn alg(oid: &str, parameters: Option<Any>) -> AlgorithmIdentifierOwned {
        AlgorithmIdentifierOwned { oid: ObjectIdentifier::new_unwrap(oid), parameters }
    }

    /// A certificate of a P-256 key as DER: what the binding reads of it is its issuer, serial and key algorithm,
    /// so its own signature is stand-in bytes.
    fn certificate(subject: &str, serial: u8) -> Vec<u8> {
        let at = |secs| Time::UtcTime(UtcTime::from_unix_duration(Duration::from_secs(secs)).unwrap());
        let tbs = x509_cert::TbsCertificate {
            version: x509_cert::Version::V3,
            serial_number: x509_cert::serial_number::SerialNumber::new(&[serial]).unwrap(),
            signature: alg("1.2.840.10045.4.3.2", None),
            issuer: x509_cert::name::Name::from_str("CN=stand-in root").unwrap(),
            validity: Validity { not_before: at(1_700_000_000), not_after: at(1_800_000_000) },
            subject: x509_cert::name::Name::from_str(&format!("CN={subject}")).unwrap(),
            subject_public_key_info: SubjectPublicKeyInfoOwned { algorithm: alg("1.2.840.10045.2.1", Some(Any::encode_from(&ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7")).unwrap())), subject_public_key: BitString::from_bytes(&[4; 65]).unwrap() },
            issuer_unique_id: None,
            subject_unique_id: None,
            extensions: None,
        };
        x509_cert::Certificate { tbs_certificate: tbs, signature_algorithm: alg("1.2.840.10045.4.3.2", None), signature: BitString::from_bytes(&[1; 8]).unwrap() }.to_der().unwrap()
    }

    fn signer() -> Signer {
        Signer::of(&certificate("stand-in seal", 1), &[certificate("stand-in intermediate", 2)]).unwrap()
    }

    /// A place after `frozen`: `before`, then a hole of `digits` zeros, then `after`; its ByteRange as the old
    /// preparation wrote it.
    fn place(frozen: &[u8], before: &[u8], digits: usize, after: &[u8]) -> Revision {
        let mut suffix = before.to_vec();
        let open = frozen.len() + suffix.len();
        suffix.push(b'<');
        suffix.extend(std::iter::repeat_n(b'0', digits));
        suffix.push(b'>');
        let close = frozen.len() + suffix.len();
        suffix.extend_from_slice(after);
        Revision { suffix, byte_range: [0, open as u64, close as u64, after.len() as u64] }
    }

    fn operation() -> Id {
        Id::of(TEST, &[b"one item of one request"])
    }

    fn content_of(frozen: &[u8], before: &[u8], after: &[u8]) -> [u8; 32] {
        Sha256::new().chain_update(frozen).chain_update(before).chain_update(after).finalize().into()
    }

    /// The `[0] IMPLICIT` form of a `SET OF`, as the organ sends it.
    fn implicit(set: &[u8]) -> Vec<u8> {
        let mut wire = set.to_vec();
        wire[0] = 0xA0;
        wire
    }

    fn ask(revision: &Revision, index: u32, attributes: Vec<u8>) -> SignAsk {
        SignAsk { operation: operation(), revision: index, byte_range: revision.byte_range, signed_attributes_der: attributes }
    }

    /// The CMS the assembler writes for `signature` over `attributes` by `signer`, hex in the hole of `revision`.
    fn sealed_output(revision: &Revision, attributes: &[u8], signature: &[u8], signer_der: &[u8], chain: &[Vec<u8>]) -> Vec<u8> {
        let cert = x509_cert::Certificate::from_der(signer_der).unwrap();
        let sha256 = alg("2.16.840.1.101.3.4.2.1", None);
        let certificates: Vec<CertificateChoices> = std::iter::once(signer_der).chain(chain.iter().map(Vec::as_slice)).map(|der| CertificateChoices::Certificate(x509_cert::Certificate::from_der(der).unwrap())).collect();
        let signer_info = SignerInfo {
            version: CmsVersion::V1,
            sid: SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber { issuer: cert.tbs_certificate.issuer.clone(), serial_number: cert.tbs_certificate.serial_number.clone() }),
            digest_alg: sha256.clone(),
            signed_attrs: Some(SignedAttributes::from_der(attributes).unwrap()),
            signature_algorithm: alg("1.2.840.10045.4.3.2", None),
            signature: OctetString::new(signature.to_vec()).unwrap(),
            unsigned_attrs: None,
        };
        let signed = SignedData {
            version: CmsVersion::V1,
            digest_algorithms: SetOfVec::try_from(vec![sha256]).unwrap(),
            encap_content_info: EncapsulatedContentInfo { econtent_type: ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1"), econtent: None },
            certificates: Some(CertificateSet(SetOfVec::try_from(certificates).unwrap())),
            crls: None,
            signer_infos: SignerInfos(SetOfVec::try_from(vec![signer_info]).unwrap()),
        };
        let der = ContentInfo { content_type: ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2"), content: Any::encode_from(&signed).unwrap() }.to_der().unwrap();
        let (open, close) = hole(FROZEN.len(), revision).unwrap();
        let mut output = [FROZEN, &revision.suffix].concat();
        let digits = hex::encode(&der).into_bytes();
        assert!(digits.len() <= close - open - 2, "the CMS fits the hole");
        output[open + 1..open + 1 + digits.len()].copy_from_slice(&digits);
        output
    }

    proptest! {
        #[test]
        fn the_key_signs_only_the_hash_of_the_attributes_over_the_place_computed_here_once_for_each_place(before in proptest::collection::vec(any::<u8>(), 0..16), half in 1usize..32, after in proptest::collection::vec(any::<u8>(), 0..16)) {
            let revisions = vec![place(FROZEN, &before, half * 2, &after), place(FROZEN, &before, half * 4, &after)];
            let mut binding = Binding::new(operation(), FROZEN, &revisions, signer()).expect("holes of zeros after the frozen bytes");
            let set = expected_attributes(&content_of(FROZEN, &before, &after), &signer());
            let asked = std::cell::Cell::new(0);
            let mut sign = |prehash: &[u8; 32]| -> Result<Vec<u8>, Refusal> {
                asked.set(asked.get() + 1);
                assert_eq!(prehash.as_slice(), Sha256::digest(&set).as_slice(), "Secret is handed the hash of the attributes over the place");
                Ok(b"stand-in signature".to_vec())
            };
            prop_assert!(binding.sign_ask(&ask(&revisions[0], 0, implicit(&set)), &mut sign).is_ok());
            prop_assert!(binding.sign_ask(&ask(&revisions[0], 0, implicit(&set)), &mut sign).is_err(), "once for each place");
            // The second rung of the ladder is a place of its own (FIX 6270).
            prop_assert!(binding.sign_ask(&ask(&revisions[1], 1, implicit(&set)), &mut sign).is_ok());
            prop_assert_eq!(asked.get(), 2);
        }

        #[test]
        fn a_key_that_signs_and_still_fails_spends_its_place_and_is_not_used_again_for_it(before in proptest::collection::vec(any::<u8>(), 0..16), half in 1usize..32, after in proptest::collection::vec(any::<u8>(), 0..16)) {
            // Old binding.rs: "On record before the key runs: a key may sign and still fail."
            let revisions = vec![place(FROZEN, &before, half * 2, &after)];
            let mut binding = Binding::new(operation(), FROZEN, &revisions, signer()).unwrap();
            let set = expected_attributes(&content_of(FROZEN, &before, &after), &signer());
            let used = std::cell::Cell::new(0);
            let failed = binding.sign_ask(&ask(&revisions[0], 0, implicit(&set)), |_| {
                used.set(used.get() + 1);
                Err(Refusal::new(crate::words::INPUT_REFUSED, "stand-in: the key ran, then its answer was lost".to_string()))
            });
            prop_assert!(failed.is_err());
            let again = binding.sign_ask(&ask(&revisions[0], 0, implicit(&set)), |_| {
                used.set(used.get() + 1);
                Ok(b"stand-in signature".to_vec())
            });
            prop_assert!(again.is_err(), "one use of the key for each signature place");
            prop_assert_eq!(used.get(), 1);
        }

        #[test]
        fn an_ask_for_another_range_operation_place_or_digest_is_refused_before_secret_is_asked(shift in 1u64..8, which in 0usize..5) {
            let revisions = vec![place(FROZEN, b"\n1 0 obj /Contents ", 8, b" endobj")];
            let mut binding = Binding::new(operation(), FROZEN, &revisions, signer()).unwrap();
            let set = expected_attributes(&content_of(FROZEN, b"\n1 0 obj /Contents ", b" endobj"), &signer());
            let good = ask(&revisions[0], 0, implicit(&set));
            let mut bad = good.clone();
            match which {
                0 => bad.byte_range[1] -= shift,
                1 => bad.byte_range[3] += shift,
                2 => bad.operation = Id::of(TEST, &[b"another item"]),
                3 => bad.revision = 1 + shift as u32,
                _ => bad.signed_attributes_der = implicit(&expected_attributes(&[shift as u8; 32], &signer())),
            }
            let asked = std::cell::Cell::new(0);
            let answer = binding.sign_ask(&bad, |_| {
                asked.set(1);
                Ok(Vec::new())
            });
            prop_assert!(answer.is_err());
            prop_assert_eq!(asked.get(), 0, "Secret is not asked");
            prop_assert!(binding.sign_ask(&good, |_| Ok(b"sig".to_vec())).is_ok(), "a refused ask spends no place");
        }
    }

    #[test]
    fn a_sealed_output_is_admitted_only_with_the_issued_signature_in_its_hole_and_its_bytes_unchanged_outside() {
        let (before, after) = (b"\n9 0 obj << /Contents ".as_slice(), b" >> endobj\n%%EOF\n".as_slice());
        let revisions = vec![place(FROZEN, before, 4096, after)];
        let mut binding = Binding::new(operation(), FROZEN, &revisions, signer()).unwrap();
        let set = expected_attributes(&content_of(FROZEN, before, after), &signer());
        let signature = binding.sign_ask(&ask(&revisions[0], 0, implicit(&set)), |_| Ok(b"stand-in signature".to_vec())).unwrap();
        let (seal, chain) = (certificate("stand-in seal", 1), vec![certificate("stand-in intermediate", 2)]);
        let output = sealed_output(&revisions[0], &set, &signature, &seal, &chain);
        let admitted = binding.admit(&output, false).expect("the issued signature, the bytes unchanged");
        assert_eq!(admitted.byte_range, revisions[0].byte_range);
        assert!(output.starts_with(FROZEN), "the frozen bytes are its exact start");
        // One byte changed outside the hole: refused. In the frozen bytes too.
        for at in [FROZEN.len() + 1, 3, output.len() - 2] {
            let mut changed = output.clone();
            changed[at] ^= 1;
            assert!(binding.admit(&changed, false).is_err(), "byte {at} changed");
        }
        // Another signature, or a certificate set short of the chain: refused.
        assert!(binding.admit(&sealed_output(&revisions[0], &set, b"another signature", &seal, &chain), false).is_err());
        assert!(binding.admit(&sealed_output(&revisions[0], &set, &signature, &seal, &[]), false).is_err());
        // Bytes after the place: only when a later revision is allowed.
        let longer = [output.as_slice(), b"\n% validation data"].concat();
        assert!(binding.admit(&longer, false).is_err());
        assert!(binding.admit(&longer, true).is_ok());
    }

    #[test]
    fn a_place_is_a_hole_of_an_even_non_zero_count_of_zeros_after_the_frozen_bytes() {
        assert!(hole(FROZEN.len(), &place(FROZEN, b"x", 4, b"y")).is_some());
        assert!(hole(FROZEN.len(), &place(FROZEN, b"x", 3, b"y")).is_none(), "an odd count of hex digits");
        assert!(hole(FROZEN.len(), &place(FROZEN, b"x", 0, b"y")).is_none(), "no digit");
        let mut not_zeros = place(FROZEN, b"x", 4, b"y");
        not_zeros.suffix[2] = b'1';
        assert!(hole(FROZEN.len(), &not_zeros).is_none(), "a hole that holds anything but zeros");
        let mut inside_frozen = place(FROZEN, b"", 4, b"y");
        inside_frozen.byte_range[1] -= 1;
        assert!(hole(FROZEN.len(), &inside_frozen).is_none(), "a hole that starts inside the frozen bytes");
        let mut short = place(FROZEN, b"x", 4, b"y");
        short.byte_range[3] -= 1;
        assert!(hole(FROZEN.len(), &short).is_none(), "a range that does not run to the end");
        let mut not_from_start = place(FROZEN, b"x", 4, b"y");
        not_from_start.byte_range[0] = 1;
        assert!(hole(FROZEN.len(), &not_from_start).is_none());
        assert!(Binding::new(operation(), FROZEN, &[], signer()).is_err(), "no place at all");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 f6dc318533b2999cc022b778517a73a7b8cea5b12c4e8489809ca7032c10f47a");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
