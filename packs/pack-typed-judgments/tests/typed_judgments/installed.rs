//! Installed and used with no step by hand (guide, part 6, the first of the four every pack owes).

use core_gate::{Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::scope::Place;
use pack_typed_judgments::forms::RungsSeated;
use pack_typed_judgments::values::Rung;
use pack_typed_judgments::{PACK, body, declaration, verbs, words};
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("judge.real_vault_test");

/// The firings of the fit job in `receipts`: the pack's own act under its own Grant.
fn firings(receipts: &[Receipt]) -> Vec<&Receipt> {
    receipts.iter().filter(|r| r.verb == verbs::FIT_RUN && r.actor == pack_holder(&PACK) && !r.under.is_empty()).collect()
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let report = vault.install(&declaration());
    let fired = firings(&report.receipts);
    assert_eq!(fired.len(), 1, "the fit job fires at the first tick after the install, with no ask and no Grant by hand");
    assert_eq!(fired[0].end, ReceiptEnd::Applied);
    // `standing-questions` is not installed here: the nested `standq.labels` is refused, the run is done and its
    // receipt says that the read was not served (it fits and deletes nothing).
    assert_eq!(fired[0].word, Some(words::LABELS_NOT_SERVED));
    let seated: RungsSeated = vault.owner(verbs::RUNGS, &(), Place::whole_world(Id::of(TEST, &[b"home"])));
    let rungs: Vec<(Rung, bool)> = seated.rungs.iter().map(|r| (r.rung, r.seated)).collect();
    assert_eq!(
        rungs,
        [(Rung::Rule, true), (Rung::Head, false), (Rung::DecisionWire, false), (Rung::LabelRead, false), (Rung::Large, false)],
        "the default list in order; no model rung is seated without an offer of model-routing"
    );
}

#[test]
fn b4_judge_rungs_shows_two_seated_rungs_when_decision_wire_offer_bound() {
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::setting::Value;
    use pack_model_routing as hub;
    use pack_model_routing::forms::{
        CallKind, Locality, Model, Offer, PaidBy, Provider, RowsChanged,
    };
    use pack_typed_judgments::rungs::DECISION_WIRE;

    let build = Build::default()
        .with_pack(hub::declaration(), hub::body())
        .with_pack(declaration(), body());
    let mut vault = Vault::open(build);
    vault.install(&hub::declaration());
    vault.install(&declaration());
    let place = Place::whole_world(Id::of(TEST, &[b"home"]));
    let provider = Provider {
        name: "house".into(),
        filler: Name::new("offline"),
        locality: Locality::ThirdParty,
        host: Some("house.invalid".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: [(CallKind::Score, "score".into())].into(),
        requests_a_minute: 0,
        cache: Default::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let _: RowsChanged = vault.owner(hub::verbs::PROVIDER_PUT, &provider, place);
    let model = Model {
        id: "house/scorer".into(),
        kinds: vec![CallKind::Score],
        takes_images: false,
        takes_audio: false,
        context_tokens: 4096,
        max_output_tokens: 512,
        prices: Default::default(),
        descriptions: ["scorer".into(), String::new(), String::new(), String::new()],
        scores: vec![],
        retires_at: None,
        abilities: vec![],
    };
    let _: RowsChanged = vault.owner(hub::verbs::MODEL_PUT, &model, place);
    let offer = Offer {
        name: "scorer".into(),
        model: model.id,
        provider: provider.name,
        wire_model: "scorer".into(),
        kinds: model.kinds,
        paid: PaidBy::Free,
    };
    let _: RowsChanged = vault.owner(hub::verbs::OFFER_PUT, &offer, place);

    let seated = |vault: &mut Vault| {
        let shown: RungsSeated = vault.owner(verbs::RUNGS, &(), place);
        shown
            .rungs
            .into_iter()
            .filter(|r| r.seated)
            .map(|r| r.rung)
            .collect::<Vec<_>>()
    };
    assert_eq!(seated(&mut vault), [Rung::Rule]);
    let roles = [(
        DECISION_WIRE.into(),
        Value::List(vec![Value::Text(offer.name)]),
    )];
    vault.put_setting(hub::keys::ROLES, Value::Map(roles.into()));
    assert_eq!(seated(&mut vault), [Rung::Rule, Rung::DecisionWire]);
}
