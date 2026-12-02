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
