//! A role kept on this machine (the Setting [`keys::LOCAL_ONLY`]), and where the answer of a model call says it ran.
//! The role `chat` is bound to an offer of this machine's own (`filler-a`: its provider names no host), then to one
//! elsewhere (`filler-b`) that serves every request; each filler counts the requests it is handed.

use super::fillers::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_model_routing::forms::{
    AttemptAnsweredWithHost, AttemptAsked, Bind, CallAnsweredWithHost, CallAsked, CallKind,
    ChooseAsked, ChosenWithHost, FailureClass, Locality, ModelDescribed, OffersAsked, OffersShown,
    RowsChanged, Season, SlotAnswer, Unable,
};
use pack_model_routing::{effects, keys, verbs};
use proofs_host::{Vault, refused};
use std::collections::BTreeMap;

const DAY_MS: u64 = 86_400_000;
/// Where `filler-b` answers (`fillers::catalogue_at`).
const ELSEWHERE: &str = "filler-b.example.com";

fn fails(_: u64, _: Moment) -> SlotAnswer {
    fails_with(FailureClass::ServerError)
}

/// A reply that reads as a choice of the one model put to it.
fn chooses(_: u64, _: Moment) -> SlotAnswer {
    served_text(r#"{"model":"family/filler-a"}"#)
}

/// The offer of this machine's own is not ready before the first day's tick: no report says that its model is here.
fn here_then_elsewhere(here: Offered, elsewhere: Script) -> Vault {
    let here = Offered {
        on_this_machine: true,
        ..here
    };
    vault_with(&[here, offered("filler-b", elsewhere)])
}

fn keep_here(vault: &mut Vault, roles: &[&str]) {
    let roles = roles.iter().map(|role| Value::Text(role.to_string()));
    vault.put_setting(keys::LOCAL_ONLY, Value::List(roles.collect()));
}

fn attempt_at(pack: &str) -> AttemptAsked {
    AttemptAsked {
        offer: offer_of(pack),
        kind: CallKind::Generate,
        call: chat(),
        ends_when_held: false,
    }
}

// Proof 1 of the row. The offer here is down in two ways: its model is not on this machine, or it is asked and
// fails. The walk, a walk that names a voice and no provider, and an attempt that names the offer elsewhere by hand
// are refused with the one word, which names the Setting; the same two offers serve a role the Setting does not name.
#[test]
fn a_role_kept_here_whose_offer_here_is_down_is_refused_by_name_and_the_offer_elsewhere_next_in_its_list_is_handed_no_request()
 {
    let down: [(Script, bool); 2] = [(serves, false), (fails, true)];
    for (here, ready) in down {
        let mut vault = here_then_elsewhere(offered("filler-a", here), serves);
        if ready {
            vault.tick_after(DAY_MS);
        }
        keep_here(&mut vault, &["chat"]);
        let speaks = CallAsked {
            voice: Some("a-voice".to_string()),
            ..chat()
        };
        for answer in [
            vault.owner_answer(verbs::GENERATE, &chat(), home()),
            vault.owner_answer(verbs::GENERATE, &speaks, home()),
            vault.owner_answer(verbs::ATTEMPT_FREE, &attempt_at("filler-b"), home()),
        ] {
            let refusal = refused(answer);
            assert_eq!(refusal.word, FailureClass::RouteRefused.word(), "{refusal}");
            assert!(refusal.why.contains(keys::LOCAL_ONLY.as_str()), "{refusal}");
        }
        assert_eq!(requests_at(&mut vault, "filler-a") > 0, ready);
        assert_eq!(requests_at(&mut vault, "filler-b"), 0, "nothing left");
        let other = CallAsked {
            bind: Bind::Role("choose".to_string()),
            ..chat()
        };
        let served: CallAnsweredWithHost = vault.owner(verbs::GENERATE, &other, home());
        assert_eq!(served.host.as_deref(), Some(ELSEWHERE));
        assert_eq!(requests_at(&mut vault, "filler-b"), 1, "the count counts");
    }
}

type Ran = (Locality, Option<String>);

/// Where the answers of a walk, of an attempt at the offer of `pack` and of a choice say that they ran.
fn said_to_run(vault: &mut Vault, pack: &str) -> [Ran; 3] {
    let walk: CallAnsweredWithHost = vault.owner(verbs::GENERATE, &chat(), home());
    let attempt: AttemptAnsweredWithHost =
        vault.owner(verbs::ATTEMPT_FREE, &attempt_at(pack), home());
    let question = ChooseAsked {
        task: "a task".to_string(),
        models: vec![ModelDescribed {
            model: "family/filler-a".to_string(),
            description: "a model".to_string(),
        }],
    };
    let choice: ChosenWithHost = vault.owner(verbs::CHOOSE, &question, home());
    [
        (walk.served.locality, walk.host),
        (attempt.locality, attempt.host),
        (choice.locality, choice.host),
    ]
}

// Proof 2 of the row. No Setting is put at first: off is the default, and the offer elsewhere answers.
#[test]
fn the_answer_of_every_model_call_names_the_host_it_went_to_or_says_this_machine_whether_its_role_is_kept_here_or_not()
 {
    let mut vault = here_then_elsewhere(offered("filler-a", chooses), chooses);
    let elsewhere: Ran = (Locality::ThirdParty, Some(ELSEWHERE.to_string()));
    let on_this_machine: Ran = (Locality::OnDevice, None);
    let said = said_to_run(&mut vault, "filler-b");
    assert!(said.iter().all(|said| said == &elsewhere), "{said:?}");
    vault.tick_after(DAY_MS);
    for kept in [Vec::new(), vec!["chat", "choose"]] {
        keep_here(&mut vault, &kept);
        let said = said_to_run(&mut vault, "filler-a");
        let here = said.iter().all(|said| said == &on_this_machine);
        assert!(here, "kept here: {kept:?}: {said:?}");
    }
}

// A walk that was bound before the Setting was put, and waited on a person's yes for its offer here. That offer
// fails after the yes, and the walk goes on by the Setting as it stands THEN.
#[test]
fn a_role_put_on_this_machine_while_its_walk_waits_sends_the_next_offer_of_that_walk_nothing() {
    for kept in [false, true] {
        let asks = Offered {
            asks_first: true,
            ..offered("filler-a", fails)
        };
        let mut vault = here_then_elsewhere(asks, serves);
        vault.tick_after(DAY_MS);
        let member = vault.let_in("member-a", Some(home()));
        let waits = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
        let CallAnswer::Held { receipt: walk, .. } = waits else {
            panic!("the walk waits on the held entry of its offer here: {waits:?}")
        };
        if kept {
            keep_here(&mut vault, &["chat"]);
        }
        let (receipts, _) = vault.confirm_every_open_ask();
        let refused = receipts.iter().any(|receipt| {
            receipt.call == walk.call
                && receipt.end == ReceiptEnd::Refused
                && receipt.word == Some(FailureClass::RouteRefused.word())
        });
        assert_eq!(refused, kept, "{receipts:?}");
        assert_eq!(requests_at(&mut vault, "filler-a"), 1, "asked once, here");
        assert_eq!(requests_at(&mut vault, "filler-b"), u64::from(!kept));
    }
}

fn bind_season_chat(vault: &mut Vault, offers: Vec<String>) {
    let season = Season {
        name: "latest".to_string(),
        roles: BTreeMap::from([
            ("chat".to_string(), offers.clone()),
            ("choose".to_string(), offers),
        ]),
        replaced: None,
    };
    let changed: RowsChanged = vault.owner(verbs::SEASON_PUT, &season, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

#[test]
fn a_call_with_bind_on_device_refuses_off_machine_offers_even_without_local_only_setting() {
    let down: [(Script, bool); 2] = [(serves, false), (fails, true)];
    for (here, ready) in down {
        let mut vault = here_then_elsewhere(offered("filler-a", here), serves);
        if ready {
            vault.tick_after(DAY_MS);
        }
        // `model.roles.local_only` is NOT set: only `Bind::OnDevice` enforces on-device routing.
        let shown: OffersShown = vault.owner(
            verbs::OFFERS,
            &OffersAsked {
                bind: Bind::Role("chat".to_string()).on_device(),
                kind: CallKind::Generate,
            },
            home(),
        );
        assert!(
            shown.able.iter().all(|a| a.locality == Locality::OnDevice),
            "only on-device offers are able: {shown:?}"
        );
        assert!(
            shown.unable.iter().any(|p| p.offer == offer_of("filler-b")
                && p.why == Unable::Failed(FailureClass::RouteRefused)),
            "cloud offer must be passed over as RouteRefused: {shown:?}"
        );

        let on_device_call = CallAsked {
            bind: Bind::Role("chat".to_string()).on_device(),
            ..chat()
        };
        let on_device_voice = CallAsked {
            voice: Some("a-voice".to_string()),
            ..on_device_call.clone()
        };
        let on_device_scoped_cloud = CallAsked {
            bind: Bind::Scoped {
                role: "chat".to_string(),
                models: vec!["family/filler-b".to_string()],
            }
            .on_device(),
            ..chat()
        };
        let on_device_attempt_cloud = AttemptAsked {
            offer: offer_of("filler-b"),
            kind: CallKind::Generate,
            call: on_device_call.clone(),
            ends_when_held: false,
        };
        for answer in [
            vault.owner_answer(verbs::GENERATE, &on_device_call, home()),
            vault.owner_answer(verbs::GENERATE, &on_device_voice, home()),
            vault.owner_answer(verbs::GENERATE, &on_device_scoped_cloud, home()),
            vault.owner_answer(verbs::ATTEMPT_FREE, &on_device_attempt_cloud, home()),
        ] {
            let refusal = refused(answer);
            assert_eq!(refusal.word, FailureClass::RouteRefused.word(), "{refusal}");
            assert!(
                !refusal.why.contains(keys::LOCAL_ONLY.as_str()),
                "call-level refusal should not claim LOCAL_ONLY when setting is unset: {refusal}"
            );
        }
        assert_eq!(requests_at(&mut vault, "filler-a") > 0, ready);
        assert_eq!(
            requests_at(&mut vault, "filler-b"),
            0,
            "nothing sent off-machine"
        );

        // Double-nested `Bind::OnDevice` is cleanly refused without recursion.
        let nested = Bind::OnDevice(Box::new(Bind::Role("chat".to_string()).on_device()));
        let nested_call = CallAsked {
            bind: nested.clone(),
            ..chat()
        };
        for answer in [
            vault.owner_answer(verbs::GENERATE, &nested_call, home()),
            vault.owner_answer(
                verbs::OFFERS,
                &OffersAsked {
                    bind: nested,
                    kind: CallKind::Generate,
                },
                home(),
            ),
        ] {
            let refusal = refused(answer);
            assert_eq!(
                refusal.word,
                FailureClass::InvalidRequest.word(),
                "{refusal}"
            );
        }
        assert_eq!(
            requests_at(&mut vault, "filler-b"),
            0,
            "nested bind sends nothing"
        );

        // A plain call without `Bind::OnDevice` still reaches `filler-b`, proving `LOCAL_ONLY` is unset.
        let plain: CallAnsweredWithHost = vault.owner(verbs::GENERATE, &chat(), home());
        assert_eq!(plain.host.as_deref(), Some(ELSEWHERE));
        assert_eq!(requests_at(&mut vault, "filler-b"), 1);
    }

    // When the on-device offer is ready and serves, `Bind::OnDevice` serves on-device and never touches cloud.
    let mut vault = here_then_elsewhere(offered("filler-a", serves), serves);
    vault.tick_after(DAY_MS);
    let served: CallAnsweredWithHost = vault.owner(
        verbs::GENERATE,
        &CallAsked {
            bind: Bind::Role("chat".to_string()).on_device(),
            ..chat()
        },
        home(),
    );
    assert_eq!(served.served.locality, Locality::OnDevice);
    assert_eq!(served.host, None);
    assert_eq!(requests_at(&mut vault, "filler-a"), 1);
    assert_eq!(requests_at(&mut vault, "filler-b"), 0);
}

#[test]
fn a_held_bind_on_device_call_approved_after_cloud_offer_is_added_never_sends_off_machine() {
    // Part A: held at `model.generate` BEFORE `model.bind` runs; a cloud offer is added FIRST to the role before approval.
    let mut vault = here_then_elsewhere(offered("filler-a", fails), serves);
    vault.tick_after(DAY_MS);
    bind_season_chat(&mut vault, vec![offer_of("filler-a")]);
    vault.always_ask_for_effect(effects::WALK_BOUND);
    let member = vault.let_in("member-a", Some(home()));
    let call = CallAsked {
        bind: Bind::Role("chat".to_string()).on_device(),
        ..chat()
    };
    let waits = vault.call_as(&member.key, verbs::GENERATE, &call, home());
    let CallAnswer::Held { receipt: walk, .. } = waits else {
        panic!("expected held call before bind: {waits:?}");
    };
    // Add the cloud offer FIRST while the call waits for Owner approval (without setting `LOCAL_ONLY`).
    bind_season_chat(&mut vault, vec![offer_of("filler-b"), offer_of("filler-a")]);
    let mut receipts = Vec::new();
    while !vault.open_asks().is_empty() {
        let (r, _) = vault.confirm_every_open_ask();
        receipts.extend(r);
    }
    let route_refused = receipts.iter().any(|receipt| {
        receipt.call == walk.call
            && receipt.end == ReceiptEnd::Refused
            && receipt.word == Some(FailureClass::RouteRefused.word())
    });
    assert!(route_refused, "walk must end RouteRefused: {receipts:?}");
    assert_eq!(
        requests_at(&mut vault, "filler-a"),
        1,
        "local offer tried once"
    );
    assert_eq!(
        requests_at(&mut vault, "filler-b"),
        0,
        "cloud offer added before approval got zero requests"
    );

    // Part B: held mid-walk at the local offer's fill (`asks_first`), which fails after approval beside a cloud offer.
    let asks = Offered {
        asks_first: true,
        ..offered("filler-a", fails)
    };
    let mut vault = here_then_elsewhere(asks, serves);
    vault.tick_after(DAY_MS);
    let member = vault.let_in("member-b", Some(home()));
    let waits = vault.call_as(&member.key, verbs::GENERATE, &call, home());
    let CallAnswer::Held { receipt: walk, .. } = waits else {
        panic!("expected held call on local fill: {waits:?}");
    };
    let (receipts, _) = vault.confirm_every_open_ask();
    let route_refused = receipts.iter().any(|receipt| {
        receipt.call == walk.call
            && receipt.end == ReceiptEnd::Refused
            && receipt.word == Some(FailureClass::RouteRefused.word())
    });
    assert!(
        route_refused,
        "mid-walk held call must end RouteRefused: {receipts:?}"
    );
    assert_eq!(
        requests_at(&mut vault, "filler-a"),
        1,
        "local offer tried once"
    );
    assert_eq!(
        requests_at(&mut vault, "filler-b"),
        0,
        "cloud offer got zero requests"
    );
}
