use super::fillers::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_model_routing::forms::{
    AttemptAnswered, AttemptAnsweredWithHost, AttemptAsked, Bind, CallAnswered, CallAnsweredWithHost, CallAsked,
    CallKind, ChooseAsked, Chosen, ChosenWithHost, FailureClass, Locality, ModelDescribed, OffersAsked, OffersShown,
    RowsChanged, Season, SlotAnswer, Unable,
};
use pack_model_routing::{effects, keys, verbs};
use proofs_host::{Vault, decode, done, models::encode, refused};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

const DAY_MS: u64 = 86_400_000;
const ELSEWHERE: &str = "filler-b.example.com";

fn fails(_: u64, _: Moment) -> SlotAnswer {
    fails_with(FailureClass::ServerError)
}

fn chooses(_: u64, _: Moment) -> SlotAnswer {
    served_text(r#"{"model":"family/filler-a","effort":"high"}"#)
}

// The first daily report marks the local model ready.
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

type Ran = (Locality, Option<String>);

/// A reader from before the host field must see the same answer prefix.
fn from_gate<Before, Tail, Now>(v: &mut Vault, verb: core_pack_api::base::register::Name, args: &impl Serialize) -> Now
where
    Before: Serialize + DeserializeOwned,
    Tail: Serialize + DeserializeOwned,
    Now: Serialize + DeserializeOwned,
{
    let bytes = done(v.owner_answer(verb.clone(), args, home()), &verb).0;
    let answer: Now = decode(&bytes);
    let old: (Before, Tail) = decode(&bytes);
    assert_eq!(encode(&old), bytes);
    assert_eq!(encode(&answer), bytes);
    answer
}

fn said_to_run(vault: &mut Vault, pack: &str) -> [Ran; 3] {
    let walk: CallAnsweredWithHost = from_gate::<CallAnswered, Option<String>, _>(vault, verbs::GENERATE, &chat());
    let attempt: AttemptAnsweredWithHost =
        from_gate::<AttemptAnswered, Option<String>, _>(vault, verbs::ATTEMPT_FREE, &attempt_at(pack));
    let question = ChooseAsked {
        task: "a task".to_string(),
        models: vec![ModelDescribed { model: "family/filler-a".to_string(), description: "a model".to_string() }],
    };
    let choice: ChosenWithHost = from_gate::<Chosen, Ran, _>(vault, verbs::CHOOSE, &question);
    assert_eq!(choice.effort.as_deref(), Some("high"));
    [(walk.served.locality, walk.host), (attempt.locality, attempt.host), (choice.locality, choice.host)]
}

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
fn a_role_kept_here_whose_offer_here_is_down_is_refused_by_name_and_the_offer_elsewhere_next_in_its_list_is_handed_no_request()
 {
    for by_setting in [true, false] {
        for (local, ready) in [(serves as Script, false), (fails, true)] {
            let mut v = here_then_elsewhere(offered("filler-a", local), serves);
            if ready {
                assert!(v.tick_after(DAY_MS).refused.is_empty());
            }
            let mut request = chat();
            if by_setting {
                keep_here(&mut v, &["chat"]);
            } else {
                request.bind = request.bind.on_device();
                let query = OffersAsked { bind: request.bind.clone(), kind: CallKind::Generate };
                let shown: OffersShown = v.owner(verbs::OFFERS, &query, home());
                assert!(shown.able.iter().all(|a| a.locality == Locality::OnDevice), "{shown:?}");
                let why = Unable::Failed(FailureClass::RouteRefused);
                assert!(shown.unable.iter().any(|p| p.offer == offer_of("filler-b") && p.why == why));
            }
            let voice = CallAsked { voice: Some("a-voice".into()), ..request.clone() };
            let attempt = AttemptAsked { call: request.clone(), ..attempt_at("filler-b") };
            let denied = |answer| {
                let r = refused(answer);
                assert_eq!(r.word, FailureClass::RouteRefused.word(), "{r}");
                assert_eq!(r.why.contains(keys::LOCAL_ONLY.as_str()), by_setting, "{r}");
            };
            denied(v.owner_answer(verbs::GENERATE, &request, home()));
            denied(v.owner_answer(verbs::GENERATE, &voice, home()));
            if !by_setting {
                let bind = Bind::Scoped { role: "chat".into(), models: vec!["family/filler-b".into()] }.on_device();
                denied(v.owner_answer(verbs::GENERATE, &CallAsked { bind, ..chat() }, home()));
            }
            denied(v.owner_answer(verbs::ATTEMPT_FREE, &attempt, home()));
            let local_count = requests_at(&mut v, "filler-a");
            assert_eq!(local_count > 0, ready);
            assert_eq!(requests_at(&mut v, "filler-b"), 0);
            let mut plain = chat();
            if by_setting {
                plain.bind = Bind::Role("choose".into());
            } else {
                let bind = Bind::OnDevice(Box::new(request.bind));
                let nested = CallAsked { bind: bind.clone(), ..chat() };
                let query = OffersAsked { bind, kind: CallKind::Generate };
                for answer in
                    [v.owner_answer(verbs::GENERATE, &nested, home()), v.owner_answer(verbs::OFFERS, &query, home())]
                {
                    assert_eq!(refused(answer).word, FailureClass::InvalidRequest.word());
                }
                assert_eq!(requests_at(&mut v, "filler-a"), local_count);
                assert_eq!(requests_at(&mut v, "filler-b"), 0);
            }
            let served: CallAnsweredWithHost = v.owner(verbs::GENERATE, &plain, home());
            assert_eq!(served.host.as_deref(), Some(ELSEWHERE));
            assert_eq!(requests_at(&mut v, "filler-b"), 1);
        }
    }
}

#[test]
fn a_call_with_bind_on_device_uses_the_ready_local_offer() {
    let mut v = here_then_elsewhere(offered("filler-a", serves), serves);
    v.tick_after(DAY_MS);
    let request = CallAsked { bind: chat().bind.on_device(), ..chat() };
    let served: CallAnsweredWithHost = v.owner(verbs::GENERATE, &request, home());
    assert_eq!((served.served.locality, served.host), (Locality::OnDevice, None));
    assert_eq!(requests_at(&mut v, "filler-a"), 1);
    assert_eq!(requests_at(&mut v, "filler-b"), 0);
}

#[test]
fn a_held_bind_on_device_call_approved_after_cloud_offer_is_added_never_sends_off_machine() {
    use Pending::*;
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Pending {
        Plain,
        ChangeSetting,
        BeforeBind,
        Fill,
    }
    for pending in [Plain, ChangeSetting, BeforeBind, Fill] {
        let local = Offered {
            asks_first: pending != BeforeBind,
            keeps_answer: pending != BeforeBind,
            ..offered("filler-a", fails)
        };
        let mut v = here_then_elsewhere(local, serves);
        assert!(v.tick_after(DAY_MS).refused.is_empty());
        if pending == BeforeBind {
            bind_season_chat(&mut v, vec![offer_of("filler-a")]);
            v.always_ask_for_effect(effects::WALK_BOUND);
        }
        let mut call = chat();
        if matches!(pending, BeforeBind | Fill) {
            call.bind = call.bind.on_device();
        }
        let member = v.let_in("member-a", Some(home()));
        let waits = v.call_as(&member.key, verbs::GENERATE, &call, home());
        let CallAnswer::Held { receipt: walk, .. } = waits else { panic!("{pending:?}: {waits:?}") };
        match pending {
            BeforeBind => bind_season_chat(&mut v, vec![offer_of("filler-b"), offer_of("filler-a")]),
            ChangeSetting => keep_here(&mut v, &["chat"]),
            _ => {}
        }
        let (mut receipts, _) = v.confirm_every_open_ask();
        while pending == BeforeBind && !v.open_asks().is_empty() {
            receipts.extend(v.confirm_every_open_ask().0);
        }
        let blocked = receipts.iter().any(|r| {
            r.call == walk.call && r.end == ReceiptEnd::Refused && r.word == Some(FailureClass::RouteRefused.word())
        });
        assert_eq!(blocked, pending != Plain, "{pending:?}: {receipts:?}");
        assert_eq!(requests_at(&mut v, "filler-a"), 1);
        assert_eq!(requests_at(&mut v, "filler-b"), u64::from(pending == Plain));
    }
}
