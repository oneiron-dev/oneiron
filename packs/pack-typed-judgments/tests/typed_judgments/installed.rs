use super::test_model::{model, offer, provider, put};
use core_gate::ReceiptEnd;
use core_pack_api::decls::{grant::pack_holder, setting::Value};
use core_pack_api::rows::scope::Place;
use pack_model_routing::{self as hub, forms::CallKind};
use pack_typed_judgments::forms::RungsSeated;
use pack_typed_judgments::values::Rung::{self, *};
use pack_typed_judgments::{PACK, body, declaration, verbs, words};
use proofs_host::{Build, Vault, models::id};

fn check(vault: &mut Vault, expected: &[Rung]) {
    let answer: RungsSeated = vault.owner(verbs::RUNGS, &(), Place::whole_world(id("home")));
    let actual: Vec<_> = answer.rungs.into_iter().map(|r| (r.rung, r.seated)).collect();
    let order = [Rule, Head, DecisionWire, LabelRead, Large];
    assert_eq!(actual, order.map(|r| (r, expected.contains(&r))));
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let report = vault.install(&declaration());
    let mut fired = report
        .receipts
        .iter()
        .filter(|r| r.verb == verbs::FIT_RUN && r.actor == pack_holder(&PACK) && !r.under.is_empty());
    let job = fired.next().unwrap();
    assert!(fired.next().is_none());
    assert_eq!(job.end, ReceiptEnd::Applied);
    assert_eq!(job.word, Some(words::LABELS_NOT_SERVED));
    check(&mut vault, &[Rule]);
}

#[test]
fn model_rungs_need_both_a_binding_and_the_right_call_kind() {
    let build = Build::default().with_pack(hub::declaration(), hub::body()).with_pack(declaration(), body());
    let mut vault = Vault::open(build);
    vault.install(&hub::declaration());
    vault.install(&declaration());
    let place = Place::whole_world(id("home"));
    let mut house = provider("house", Some("house.invalid"));
    house.codecs.insert(CallKind::Score, "score".into());
    put(&mut vault, place, hub::verbs::PROVIDER_PUT, &house);
    for (name, kind) in [("writer", CallKind::Generate), ("scorer", CallKind::Score)] {
        let served = model(&format!("house/{name}"), kind);
        let route = offer(name, &house.name, &served, name);
        put(&mut vault, place, hub::verbs::MODEL_PUT, &served);
        put(&mut vault, place, hub::verbs::OFFER_PUT, &route);
    }
    check(&mut vault, &[Rule]);
    let all = &[DecisionWire, LabelRead, Large][..];
    for (roles, offer, expected) in [
        (&[DecisionWire][..], "scorer", &[Rule, DecisionWire][..]),
        (all, "writer", &[Rule, Large][..]),
        (all, "scorer", &[Rule, DecisionWire, LabelRead][..]),
    ] {
        let bindings = roles.iter().map(|role| (role.name().into(), Value::List(vec![Value::Text(offer.into())])));
        vault.put_setting(hub::keys::ROLES, Value::Map(bindings.collect()));
        check(&mut vault, expected);
    }
}
