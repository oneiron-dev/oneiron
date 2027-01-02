//! End-to-end Gate tests for `model.cloud_allowlist`: private project local-only lockdown,
//! offer-name and provider-name whitelisting with zero fallback, `SubsetIsStricter` across
//! `Vault` and `Project`, and strict precedence of `model.roles.local_only` and `Bind::OnDevice`.

use super::fillers::*;
use super::model;
use core_gate::core_body::part_a::setting::{READ, SET};
use core_pack_api::decls::setting::{SlotValue, Value, ValueInForce};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_setting::SettingPlace;
use pack_model_routing::forms::{
    AttemptAsked, Bind, CallAnsweredWithHost, CallAsked, CallKind, FailureClass, Locality,
    OffersAsked, OffersShown, PassedOver, RowsChanged, SlotAnswer, Unable,
};
use pack_model_routing::{keys, verbs};
use proofs_host::{Vault, done, refused};

fn fails(_: u64, _: Moment) -> SlotAnswer {
    fails_with(FailureClass::ServerError)
}

fn text_list(entries: &[&str]) -> Value {
    Value::List(
        entries
            .iter()
            .map(|entry| Value::Text((*entry).into()))
            .collect(),
    )
}

fn project_slot(place: Place) -> SettingPlace {
    let Axis::One(project_id) = place.project else {
        panic!("expected a project place, got {place:?}");
    };
    SettingPlace::Project(project_id)
}

fn set_project_allowlist(vault: &mut Vault, place: Place, value: Value) {
    let slot = SlotValue {
        key: keys::CLOUD_ALLOWLIST,
        place: project_slot(place),
        value,
    };
    done(vault.owner_answer(SET, &slot, place), &SET);
}

fn offers_at(vault: &mut Vault, bind: Bind, place: Place) -> OffersShown {
    vault.owner(
        verbs::OFFERS,
        &OffersAsked {
            bind,
            kind: CallKind::Generate,
        },
        place,
    )
}

fn able_names(shown: &OffersShown) -> Vec<&str> {
    shown
        .able
        .iter()
        .map(|entry| entry.offer.as_str())
        .collect()
}

fn assert_route_refused_in(shown: &OffersShown, offer: &str) {
    let expected = PassedOver {
        offer: offer.to_string(),
        why: Unable::Failed(FailureClass::RouteRefused),
    };
    assert!(
        shown.unable.contains(&expected),
        "expected {offer} to be RouteRefused in {shown:?}"
    );
}

#[test]
fn empty_project_cloud_allowlist_blocks_third_party_while_admitting_local() {
    let mut vault = vault_with(&[
        offered("cloud-a", serves),
        Offered {
            on_this_machine: true,
            ..offered("local-a", serves)
        },
    ]);
    let private = vault.start_project("private", home().world);
    let open = vault.start_project("open", home().world);
    set_project_allowlist(&mut vault, private, text_list(&[]));

    // Before local is ready: `private` refuses `cloud-a` on offers, generate, and attempt.
    let shown = offers_at(&mut vault, Bind::Role("chat".into()), private);
    assert!(shown.able.is_empty(), "{shown:?}");
    assert_route_refused_in(&shown, &offer_of("cloud-a"));

    let gen_refused = refused(vault.owner_answer(verbs::GENERATE, &chat(), private));
    assert_eq!(
        gen_refused.word,
        FailureClass::RouteRefused.word(),
        "{gen_refused}"
    );

    let attempt_refused =
        refused(vault.owner_answer(verbs::ATTEMPT_FREE, &attempt_at("cloud-a"), private));
    assert_eq!(
        attempt_refused.word,
        FailureClass::RouteRefused.word(),
        "{attempt_refused}"
    );
    assert!(
        attempt_refused.why.contains(keys::CLOUD_ALLOWLIST.as_str()),
        "attempt refusal must name {}: {attempt_refused}",
        keys::CLOUD_ALLOWLIST
    );
    assert_eq!(requests_at(&mut vault, "cloud-a"), 0);

    // Normal project with `Value::Absent` imposes no restriction and uses `cloud-a`.
    let open_shown = offers_at(&mut vault, Bind::Role("chat".into()), open);
    assert_eq!(able_names(&open_shown), [offer_of("cloud-a")]);
    assert_eq!(open_shown.able[0].locality, Locality::ThirdParty);
    let open_served: CallAnsweredWithHost = vault.owner(verbs::GENERATE, &chat(), open);
    assert_eq!(open_served.served.offer, offer_of("cloud-a"));
    assert_eq!(requests_at(&mut vault, "cloud-a"), 1);

    // Once the local filler reports ready, `private` serves locally and still refuses `cloud-a`.
    let _: RowsChanged = vault.owner(verbs::HERE_REPORT, &(), home());
    let shown = offers_at(&mut vault, Bind::Role("chat".into()), private);
    assert_eq!(able_names(&shown), [offer_of("local-a")]);
    assert_eq!(shown.able[0].locality, Locality::OnDevice);
    assert_route_refused_in(&shown, &offer_of("cloud-a"));

    let local_served: CallAnsweredWithHost = vault.owner(verbs::GENERATE, &chat(), private);
    assert_eq!(local_served.served.offer, offer_of("local-a"));
    assert_eq!(
        (local_served.served.locality, local_served.host),
        (Locality::OnDevice, None)
    );
    assert_eq!(requests_at(&mut vault, "local-a"), 1);
    assert_eq!(requests_at(&mut vault, "cloud-a"), 1);

    // Scoped call targeting the blocked cloud model is also refused without sending.
    let scoped = CallAsked {
        bind: Bind::Scoped {
            role: "chat".into(),
            models: vec!["family/cloud-a".into()],
        },
        ..chat()
    };
    let scoped_refused = refused(vault.owner_answer(verbs::GENERATE, &scoped, private));
    assert_eq!(
        scoped_refused.word,
        FailureClass::RouteRefused.word(),
        "{scoped_refused}"
    );
    assert_eq!(requests_at(&mut vault, "cloud-a"), 1);

    let attempt_refused =
        refused(vault.owner_answer(verbs::ATTEMPT_FREE, &attempt_at("cloud-a"), private));
    assert_eq!(
        attempt_refused.word,
        FailureClass::RouteRefused.word(),
        "{attempt_refused}"
    );
    assert!(
        attempt_refused.why.contains(keys::CLOUD_ALLOWLIST.as_str()),
        "{attempt_refused}"
    );
    assert_eq!(requests_at(&mut vault, "cloud-a"), 1);
}

#[test]
fn whitelisting_offer_or_provider_admits_only_matching_cloud_and_never_falls_back() {
    let mut vault = vault_with(&[
        offered("cloud-a", fails),
        offered("cloud-b", serves),
        offered("cloud-c", serves),
    ]);
    let model_a = model::model("family/cloud-a", CallKind::Generate);
    let sibling = model::offer("offer-cloud-a-2", "cloud-a", &model_a, &model_of("cloud-a"));
    model::put(&mut vault, home(), verbs::OFFER_PUT, &sibling);
    bind_season_chat(
        &mut vault,
        vec![
            offer_of("cloud-a"),
            sibling.name.clone(),
            offer_of("cloud-b"),
            offer_of("cloud-c"),
        ],
    );
    let proj = vault.start_project("selective", home().world);

    // 1. Provider-name whitelist admits all offers of that provider and refuses others.
    set_project_allowlist(&mut vault, proj, text_list(&["cloud-c"]));
    let shown = offers_at(&mut vault, Bind::Role("chat".into()), proj);
    assert_eq!(able_names(&shown), [offer_of("cloud-c")]);
    for blocked in [
        offer_of("cloud-a"),
        sibling.name.clone(),
        offer_of("cloud-b"),
    ] {
        assert_route_refused_in(&shown, &blocked);
    }
    let served: CallAnsweredWithHost = vault.owner(verbs::GENERATE, &chat(), proj);
    assert_eq!(served.served.offer, offer_of("cloud-c"));
    assert_eq!(
        (
            requests_at(&mut vault, "cloud-a"),
            requests_at(&mut vault, "cloud-b"),
            requests_at(&mut vault, "cloud-c"),
        ),
        (0, 0, 1)
    );

    // Provider-name `"cloud-a"` admits both `"offer-cloud-a"` and sibling `"offer-cloud-a-2"`.
    set_project_allowlist(&mut vault, proj, text_list(&["cloud-a"]));
    let shown = offers_at(&mut vault, Bind::Role("chat".into()), proj);
    assert_eq!(
        able_names(&shown),
        [offer_of("cloud-a"), sibling.name.clone()]
    );
    assert_route_refused_in(&shown, &offer_of("cloud-b"));
    assert_route_refused_in(&shown, &offer_of("cloud-c"));

    // 2. Specific offer-name whitelist admits ONLY that offer (not its provider sibling, not other
    //    providers) and never falls back when the whitelisted offer fails.
    set_project_allowlist(&mut vault, proj, text_list(&["offer-cloud-a"]));
    let shown = offers_at(&mut vault, Bind::Role("chat".into()), proj);
    assert_eq!(able_names(&shown), [offer_of("cloud-a")]);
    for blocked in [
        sibling.name.clone(),
        offer_of("cloud-b"),
        offer_of("cloud-c"),
    ] {
        assert_route_refused_in(&shown, &blocked);
    }

    let attempt_b = refused(vault.owner_answer(verbs::ATTEMPT_FREE, &attempt_at("cloud-b"), proj));
    assert_eq!(
        attempt_b.word,
        FailureClass::RouteRefused.word(),
        "{attempt_b}"
    );
    assert!(
        attempt_b.why.contains(keys::CLOUD_ALLOWLIST.as_str()),
        "{attempt_b}"
    );

    let failed = refused(vault.owner_answer(verbs::GENERATE, &chat(), proj));
    assert_eq!(failed.word, FailureClass::ServerError.word(), "{failed}");
    assert_eq!(
        (
            requests_at(&mut vault, "cloud-a"),
            requests_at(&mut vault, "cloud-b"),
            requests_at(&mut vault, "cloud-c"),
        ),
        (1, 0, 1),
        "failing whitelisted offer must never fall back to non-whitelisted offers"
    );
}

#[test]
fn subset_is_stricter_intersects_vault_and_project_and_blocks_widening() {
    let mut vault = vault_with(&[
        offered("cloud-a", serves),
        offered("cloud-b", serves),
        offered("cloud-c", serves),
    ]);
    let proj = vault.start_project("narrowed", home().world);
    let other = vault.start_project("other", home().world);

    let initial: ValueInForce = vault.owner(READ, &keys::CLOUD_ALLOWLIST, proj);
    assert_eq!(initial.value, Value::Absent);

    // Vault allows {cloud-a, cloud-b}; Project asks {cloud-b, cloud-c} -> meet is {cloud-b}.
    vault.put_setting(
        keys::CLOUD_ALLOWLIST,
        text_list(&["offer-cloud-a", "offer-cloud-b"]),
    );
    set_project_allowlist(
        &mut vault,
        proj,
        text_list(&["offer-cloud-b", "offer-cloud-c"]),
    );

    let in_proj: ValueInForce = vault.owner(READ, &keys::CLOUD_ALLOWLIST, proj);
    assert_eq!(in_proj.value, text_list(&["offer-cloud-b"]));
    let in_other: ValueInForce = vault.owner(READ, &keys::CLOUD_ALLOWLIST, other);
    assert_eq!(
        in_other.value,
        text_list(&["offer-cloud-a", "offer-cloud-b"])
    );

    let shown = offers_at(&mut vault, Bind::Role("chat".into()), proj);
    assert_eq!(able_names(&shown), [offer_of("cloud-b")]);
    assert_route_refused_in(&shown, &offer_of("cloud-a"));
    assert_route_refused_in(&shown, &offer_of("cloud-c"));

    let served: CallAnsweredWithHost = vault.owner(verbs::GENERATE, &chat(), proj);
    assert_eq!(served.served.offer, offer_of("cloud-b"));
    let attempt_c = refused(vault.owner_answer(verbs::ATTEMPT_FREE, &attempt_at("cloud-c"), proj));
    assert_eq!(
        attempt_c.word,
        FailureClass::RouteRefused.word(),
        "{attempt_c}"
    );
    assert_eq!(
        (
            requests_at(&mut vault, "cloud-a"),
            requests_at(&mut vault, "cloud-b"),
            requests_at(&mut vault, "cloud-c"),
        ),
        (0, 1, 0)
    );

    // Vault lockdown `[]` cannot be bypassed by any Project list.
    vault.put_setting(keys::CLOUD_ALLOWLIST, text_list(&[]));
    set_project_allowlist(
        &mut vault,
        proj,
        text_list(&["offer-cloud-a", "offer-cloud-b", "offer-cloud-c"]),
    );
    let locked: ValueInForce = vault.owner(READ, &keys::CLOUD_ALLOWLIST, proj);
    assert_eq!(locked.value, text_list(&[]));

    let shown = offers_at(&mut vault, Bind::Role("chat".into()), proj);
    assert!(shown.able.is_empty(), "{shown:?}");
    for offer in [
        offer_of("cloud-a"),
        offer_of("cloud-b"),
        offer_of("cloud-c"),
    ] {
        assert_route_refused_in(&shown, &offer);
    }
    let blocked = refused(vault.owner_answer(verbs::GENERATE, &chat(), proj));
    assert_eq!(blocked.word, FailureClass::RouteRefused.word(), "{blocked}");
    assert_eq!(
        (
            requests_at(&mut vault, "cloud-a"),
            requests_at(&mut vault, "cloud-b"),
            requests_at(&mut vault, "cloud-c"),
        ),
        (0, 1, 0)
    );
}

#[test]
fn local_only_and_bind_on_device_take_precedence_over_cloud_allowlist() {
    let mut vault = vault_with(&[
        offered("cloud-a", serves),
        Offered {
            on_this_machine: true,
            ..offered("local-a", serves)
        },
    ]);
    let proj = vault.start_project("precedence", home().world);
    set_project_allowlist(&mut vault, proj, text_list(&["cloud-a", "offer-cloud-a"]));

    // Sanity: plain call uses the whitelisted cloud offer.
    let plain: CallAnsweredWithHost = vault.owner(verbs::GENERATE, &chat(), proj);
    assert_eq!(plain.served.offer, offer_of("cloud-a"));
    assert_eq!(requests_at(&mut vault, "cloud-a"), 1);

    // 1. `Bind::OnDevice` still refuses `cloud-a` even when listed in `CLOUD_ALLOWLIST`.
    let on_device_bind = Bind::Role("chat".into()).on_device();
    let shown = offers_at(&mut vault, on_device_bind.clone(), proj);
    assert!(shown.able.is_empty(), "{shown:?}");
    assert_route_refused_in(&shown, &offer_of("cloud-a"));

    let on_device_call = CallAsked {
        bind: on_device_bind,
        ..chat()
    };
    let gen_refused = refused(vault.owner_answer(verbs::GENERATE, &on_device_call, proj));
    assert_eq!(
        gen_refused.word,
        FailureClass::RouteRefused.word(),
        "{gen_refused}"
    );
    assert!(
        !gen_refused.why.contains(keys::LOCAL_ONLY.as_str()),
        "{gen_refused}"
    );

    let on_device_attempt = AttemptAsked {
        call: on_device_call.clone(),
        ..attempt_at("cloud-a")
    };
    let att_refused = refused(vault.owner_answer(verbs::ATTEMPT_FREE, &on_device_attempt, proj));
    assert_eq!(
        att_refused.word,
        FailureClass::RouteRefused.word(),
        "{att_refused}"
    );
    assert!(
        !att_refused.why.contains(keys::LOCAL_ONLY.as_str()),
        "{att_refused}"
    );
    assert!(
        !att_refused.why.contains(keys::CLOUD_ALLOWLIST.as_str()),
        "{att_refused}"
    );
    assert_eq!(requests_at(&mut vault, "cloud-a"), 1);

    // 2. `model.roles.local_only` still refuses `cloud-a` even when listed in `CLOUD_ALLOWLIST`.
    vault.put_setting(keys::LOCAL_ONLY, text_list(&["chat"]));
    let shown = offers_at(&mut vault, Bind::Role("chat".into()), proj);
    assert!(shown.able.is_empty(), "{shown:?}");
    assert_route_refused_in(&shown, &offer_of("cloud-a"));

    let gen_refused = refused(vault.owner_answer(verbs::GENERATE, &chat(), proj));
    assert_eq!(
        gen_refused.word,
        FailureClass::RouteRefused.word(),
        "{gen_refused}"
    );
    assert!(
        gen_refused.why.contains(keys::LOCAL_ONLY.as_str()),
        "{gen_refused}"
    );

    let att_refused =
        refused(vault.owner_answer(verbs::ATTEMPT_FREE, &attempt_at("cloud-a"), proj));
    assert_eq!(
        att_refused.word,
        FailureClass::RouteRefused.word(),
        "{att_refused}"
    );
    assert!(
        att_refused.why.contains(keys::LOCAL_ONLY.as_str()),
        "{att_refused}"
    );
    assert_eq!(requests_at(&mut vault, "cloud-a"), 1);

    // Once local is ready, both `LOCAL_ONLY` and `Bind::OnDevice` serve locally.
    let _: RowsChanged = vault.owner(verbs::HERE_REPORT, &(), home());
    let local_via_setting: CallAnsweredWithHost = vault.owner(verbs::GENERATE, &chat(), proj);
    assert_eq!(local_via_setting.served.offer, offer_of("local-a"));
    assert_eq!(local_via_setting.served.locality, Locality::OnDevice);

    vault.clear_setting(keys::LOCAL_ONLY);
    let local_via_bind: CallAnsweredWithHost = vault.owner(verbs::GENERATE, &on_device_call, proj);
    assert_eq!(local_via_bind.served.offer, offer_of("local-a"));
    assert_eq!(local_via_bind.served.locality, Locality::OnDevice);
    assert_eq!(requests_at(&mut vault, "cloud-a"), 1);
    assert_eq!(requests_at(&mut vault, "local-a"), 2);
}
