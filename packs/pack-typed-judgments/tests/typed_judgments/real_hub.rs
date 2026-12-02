//! One door against the REAL hub `model` (the crate `pack-model-routing`, landed, a dev-dependency), not a stand-in of
//! it: the hub, one filler of its port `model.slot` and this pack in one rooted vault, the catalogue put by the Owner
//! through the hub's own verbs. The filler is the hub's own tests' set-up (`packs/pack-model-routing/tests/
//! model_routing/fillers.rs`), cut to what one kind needs: it serves `Score` and answers as their filler answers.
//! A call this pack's body makes runs with the pack in the chain of holders, so the pack's own Grant must name it.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_model_routing::forms as theirs;
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{CacheWindows, CallKind, Finish, Locality, Model, ModelHere, Offer, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, Terminal};
use pack_model_routing::{port, verbs as hub};
use pack_typed_judgments::forms::RungsSeated;
use pack_typed_judgments::model_forms as ours;
use pack_typed_judgments::values::Rung;
use pack_typed_judgments::{body, declaration, rungs, verbs};
use proofs_host::{Build, Vault};
use serde::Serialize;
use std::collections::BTreeMap;

const FILLER: &str = "score-filler";

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("judge.real_hub_test"), &[b"home"]))
}

/// A filler of `model.slot` that serves one model for `Score` and answers a text, as the hub's own test filler does.
struct Filler {
    declaration: Declaration,
}

fn filler() -> Filler {
    let (describe, serve) = (Name::new("score-filler.describe"), Name::new("score-filler.serve"));
    let mut d = Declaration::new(Name::new(FILLER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::new("score-filler.request_rows");
    d.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
    let entry = VerbDecl::write(serve.clone(), form::SLOT_REQUEST, form::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[effect]).filling(port::SLOT, port::SERVE);
    d.verbs = vec![VerbDecl::read(describe.clone(), form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE), entry];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [describe, serve].into_iter().collect();
    Filler { declaration: d }
}

impl CompiledBody for Filler {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(Name::new("score-filler.unreadable"), "not the port's form"))?;
        let output = if name.as_str().ends_with(".describe") {
            let here = ModelHere { model: format!("{FILLER}-model"), ready: true, kinds: vec![CallKind::Score] };
            postcard::to_allocvec(&SlotDescribed { models: vec![here], serve_keeps_no_answer: false })
        } else {
            let terminal = Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None };
            postcard::to_allocvec(&SlotAnswer::Served { parts: vec![Part::Score { index: 0, score: 0.5 }], terminal })
        };
        Ok(Answer { output: output.expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn put<T: Serialize>(vault: &mut Vault, verb: Name, row: &T) {
    let changed: RowsChanged = vault.owner(verb, row, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

/// The hub, the filler and this pack, installed with the core's verb; one free offer for `Score`, a provider with a
/// bare host, and the season that binds the decision wire's role to it.
fn vault_with_the_real_hub() -> Vault {
    let filler = filler();
    let declarations = [pack_model_routing::declaration(), filler.declaration.clone(), declaration()];
    let build = Build::default().with_pack(declarations[0].clone(), pack_model_routing::body()).with_pack(declarations[1].clone(), filler).with_pack(declarations[2].clone(), body());
    let mut vault = Vault::open(build);
    for d in &declarations {
        vault.install(d);
    }
    let provider = Provider {
        name: FILLER.into(),
        filler: Name::new(FILLER),
        locality: Locality::ThirdParty,
        host: Some("scores.example.com".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Score, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model {
        id: format!("family/{FILLER}"),
        kinds: vec![CallKind::Score],
        takes_images: false,
        takes_audio: false,
        context_tokens: 100_000,
        max_output_tokens: 1_000,
        prices: Prices::default(),
        descriptions: ["a model".to_string(), String::new(), String::new(), String::new()],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offer = Offer { name: "offer-score".into(), model: model.id.clone(), provider: FILLER.into(), wire_model: format!("{FILLER}-model"), kinds: vec![CallKind::Score], paid: PaidBy::Free };
    put(&mut vault, hub::PROVIDER_PUT, &provider);
    put(&mut vault, hub::MODEL_PUT, &model);
    put(&mut vault, hub::OFFER_PUT, &offer);
    let season = Season { name: "latest".into(), roles: BTreeMap::from([(rungs::DECISION_WIRE.to_string(), vec!["offer-score".to_string()])]), replaced: None };
    put(&mut vault, hub::SEASON_PUT, &season);
    vault
}

/// `judge.rungs` asks the real hub's `model.offers` inside its own act: with a free offer bound to the decision
/// wire's role, that rung is seated and no other model rung is. Red while the pack's Grant does not name
/// `model.offers` (the inner call is refused `grant.missing_power` and the rung reads as not seated). The request
/// and the answer of `model.offers` are compared byte for byte between this pack's copy and the hub's own forms.
#[test]
fn judge_rungs_seats_the_rung_a_free_offer_of_the_real_hub_is_bound_to() {
    let mut vault = vault_with_the_real_hub();
    let seated: RungsSeated = vault.owner(verbs::RUNGS, &(), home());
    let rungs: Vec<(Rung, bool)> = seated.rungs.iter().map(|r| (r.rung, r.seated)).collect();
    assert_eq!(rungs, [(Rung::Rule, true), (Rung::Head, false), (Rung::DecisionWire, true), (Rung::LabelRead, false), (Rung::Large, false)]);

    let asked = ours::OffersAsked { bind: ours::Bind::Role(rungs::DECISION_WIRE.into()), kind: ours::CallKind::Score };
    let theirs_asked = theirs::OffersAsked { bind: theirs::Bind::Role(rungs::DECISION_WIRE.into()), kind: CallKind::Score };
    assert_eq!(postcard::to_allocvec(&asked).unwrap(), postcard::to_allocvec(&theirs_asked).unwrap(), "model.offers' request");
    let shown_ours: ours::OffersShown = vault.owner(ours::names::OFFERS, &asked, home());
    let shown_theirs: theirs::OffersShown = vault.owner(hub::OFFERS, &theirs_asked, home());
    assert_eq!(postcard::to_allocvec(&shown_ours).unwrap(), postcard::to_allocvec(&shown_theirs).unwrap(), "model.offers' answer");
    assert_eq!(shown_ours.able.iter().map(|o| (o.offer.as_str(), o.paid.clone())).collect::<Vec<_>>(), [("offer-score", ours::PaidBy::Free)]);
}
