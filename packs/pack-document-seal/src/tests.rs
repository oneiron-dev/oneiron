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
fn s9_the_pack_asks_no_grant_for_itself_beyond_the_entry_powers_of_the_port_it_fills() {
    let d = declaration();
    let entries: Vec<_> = d.verbs.iter().filter(|verb| verb.fills.is_some()).map(|verb| verb.name.clone()).collect();
    assert_eq!(entries, verbs::ENTRIES.to_vec(), "one entry per operation, in the port's order");
    assert_eq!(d.grant_asked.powers.iter().cloned().collect::<Vec<_>>(), { let mut sorted = entries.clone(); sorted.sort(); sorted });
    assert_eq!(d.ports_filled, vec![port::SEAL]);
    assert!(d.ports_offered.is_empty() && d.hears.is_empty() && d.jobs.is_empty());
}

#[test]
fn the_two_risky_settings_are_the_revocation_origins_and_the_default_identity() {
    let risky: Vec<_> = declaration().keys.iter().filter(|key| key.set_by == SetBy::Risky).map(|key| key.name.clone()).collect();
    assert_eq!(risky, vec![keys::REVOCATION_ORIGINS, keys::IDENTITY_DEFAULT]);
}

#[test]
fn the_identity_set_is_the_one_write_and_no_role_preset_gives_it() {
    let d = declaration();
    let writes: Vec<_> = d.verbs.iter().filter(|verb| verb.is_write()).map(|verb| verb.name.clone()).collect();
    assert_eq!(writes, vec![verbs::IDENTITY_SET]);
    assert!(d.words.role_presets.iter().all(|preset| !preset.powers.contains(&verbs::IDENTITY_SET)));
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
    use crate::binding::{Binding, Revision, SignAsk, hole};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use proptest::prelude::*;
    use sha2::{Digest, Sha256};

    const TEST: Purpose = Purpose::new("seal.unit_test");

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

    proptest! {
        #[test]
        fn the_key_signs_only_the_hash_computed_here_over_the_place_once_for_each_place(frozen in proptest::collection::vec(any::<u8>(), 1..64), before in proptest::collection::vec(any::<u8>(), 0..16), half in 1usize..32, after in proptest::collection::vec(any::<u8>(), 0..16)) {
            let revisions = vec![place(&frozen, &before, half * 2, &after), place(&frozen, &before, half * 4, &after)];
            let mut binding = Binding::new(operation(), &frozen, &revisions).expect("holes of zeros after the frozen bytes");
            let ask = SignAsk { operation: operation(), revision: 0, byte_range: revisions[0].byte_range };
            let expected: [u8; 32] = Sha256::new().chain_update(&frozen).chain_update(&before).chain_update(&after).finalize().into();
            prop_assert_eq!(binding.admit_sign_ask(&ask).expect("the first ask"), expected);
            prop_assert!(binding.admit_sign_ask(&ask).is_err(), "once for each place");
            // The second rung of the ladder is a place of its own (FIX 6270).
            let second = SignAsk { revision: 1, byte_range: revisions[1].byte_range, ..ask.clone() };
            prop_assert!(binding.admit_sign_ask(&second).is_ok());
        }

        #[test]
        fn an_ask_for_another_range_another_operation_or_no_place_of_this_call_is_refused(shift in 1u64..8, which in 0usize..4) {
            let frozen = b"%PDF-1.7 frozen".to_vec();
            let revisions = vec![place(&frozen, b"\n1 0 obj /Contents ", 8, b" endobj")];
            let mut binding = Binding::new(operation(), &frozen, &revisions).unwrap();
            let good = SignAsk { operation: operation(), revision: 0, byte_range: revisions[0].byte_range };
            let mut bad = good.clone();
            match which {
                0 => bad.byte_range[1] -= shift,
                1 => bad.byte_range[3] += shift,
                2 => bad.operation = Id::of(TEST, &[b"another item"]),
                _ => bad.revision = 1 + shift as u32,
            }
            prop_assert!(binding.admit_sign_ask(&bad).is_err());
            prop_assert!(binding.admit_sign_ask(&good).is_ok(), "a refused ask signs nothing and spends no place");
        }
    }

    #[test]
    fn a_place_is_a_hole_of_an_even_non_zero_count_of_zeros_after_the_frozen_bytes() {
        let frozen = b"%PDF-1.7 frozen";
        assert!(hole(frozen.len(), &place(frozen, b"x", 4, b"y")).is_some());
        assert!(hole(frozen.len(), &place(frozen, b"x", 3, b"y")).is_none(), "an odd count of hex digits");
        assert!(hole(frozen.len(), &place(frozen, b"x", 0, b"y")).is_none(), "no digit");
        let mut not_zeros = place(frozen, b"x", 4, b"y");
        not_zeros.suffix[2] = b'1';
        assert!(hole(frozen.len(), &not_zeros).is_none(), "a hole that holds anything but zeros");
        let mut inside_frozen = place(frozen, b"", 4, b"y");
        inside_frozen.byte_range[1] -= 1;
        assert!(hole(frozen.len(), &inside_frozen).is_none(), "a hole that starts inside the frozen bytes");
        let mut short = place(frozen, b"x", 4, b"y");
        short.byte_range[3] -= 1;
        assert!(hole(frozen.len(), &short).is_none(), "a range that does not run to the end");
        let mut not_from_start = place(frozen, b"x", 4, b"y");
        not_from_start.byte_range[0] = 1;
        assert!(hole(frozen.len(), &not_from_start).is_none());
        assert!(Binding::new(Id::of(TEST, &[b"x"]), frozen, &[]).is_err(), "no place at all");
    }
}
