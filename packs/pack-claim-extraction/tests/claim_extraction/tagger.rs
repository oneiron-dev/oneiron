//! The stand-in of the outside tagger behind the port `model.slot` of the landed pack `model-routing`, as the pack
//! `tagging`'s own tests write it (`packs/pack-tagging/tests/tagging/standins.rs`, module `tagger`): it answers the
//! JSON its key `tagger.answer` holds, so the tags a turn gets are made by the tagger the vault arms
//! (`MadeBy::Tagger`), never held tags an import hands in.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{CacheWindows, CallKind, Finish, Locality, Model, ModelHere, Offer, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, Terminal};
use pack_model_routing::{port, verbs};
use proofs_host::Vault;
use std::collections::BTreeMap;

pub const PACK: Name = Name::new("tagger");
const DESCRIBE: Name = Name::new("tagger.describe");
const SERVE: Name = Name::new("tagger.serve");
/// The JSON the tagger answers.
pub const ANSWER: Name = Name::new("tagger.answer");
const MODEL: &str = "stand-in/tagger-v1";
const OFFER: &str = "offer-stand-in-tagger-v1";
/// The role the serving pack binds the purpose `tag` to.
const ROLE: &str = "extraction_encoder";

pub struct Tagger(Declaration);

pub fn tagger() -> (Declaration, Tagger) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: Name::new("tagger.request_rows"), guarded: false }];
    let mut serve = VerbDecl::write(SERVE, form::SLOT_REQUEST, form::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[Name::new("tagger.request_rows")]).filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![VerbDecl::read(DESCRIBE, form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE), serve];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [DESCRIBE, SERVE].into_iter().collect();
    d.keys = vec![KeyDecl::new(ANSWER, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable)];
    (d.clone(), Tagger(d))
}

impl CompiledBody for Tagger {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let output = if *name == DESCRIBE {
            postcard::to_allocvec(&SlotDescribed { models: vec![ModelHere { model: MODEL.into(), ready: true, kinds: vec![CallKind::Tag] }], serve_keeps_no_answer: true })
        } else {
            let answer = cx.settings.get(&ANSWER).and_then(Value::as_text).unwrap_or_default().to_string();
            postcard::to_allocvec(&SlotAnswer::Served { parts: vec![Part::Text { text: answer, signature: None }], terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } })
        };
        Ok(Answer { output: output.expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The serving pack's catalogue for the tag slot at `place`, put by the Owner through that pack's own verbs.
pub fn catalogue_at(vault: &mut Vault, place: Place) {
    fn put<T: serde::Serialize>(vault: &mut Vault, verb: Name, row: &T, place: Place) {
        let frame = ActInput { args: postcard::to_allocvec(row).expect("plain data"), ..ActInput::default() };
        let changed: RowsChanged = proofs_host::decode(&proofs_host::done(vault.call(None, verb.clone(), frame, place), &verb).0);
        assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
    }
    let provider = Provider { name: "tagger".into(), filler: PACK, locality: Locality::ThirdParty, host: Some("tagger.example.com".into()), base_path: "/v1".into(), login: None, codecs: BTreeMap::from([(CallKind::Tag, "stand-in.tag".to_string())]), requests_a_minute: 0, cache: CacheWindows::default(), prepaid: false, sends_output_cap: false, max_output_tokens: 0 };
    put(vault, verbs::PROVIDER_PUT, &provider, place);
    let model = Model { id: MODEL.into(), kinds: vec![CallKind::Tag], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 1_000, prices: Prices::default(), descriptions: ["a tagger".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    put(vault, verbs::MODEL_PUT, &model, place);
    put(vault, verbs::OFFER_PUT, &Offer { name: OFFER.into(), model: MODEL.into(), provider: "tagger".into(), wire_model: MODEL.into(), kinds: vec![CallKind::Tag], paid: PaidBy::Free }, place);
    put(vault, verbs::SEASON_PUT, &Season { name: "latest".into(), roles: BTreeMap::from([(ROLE.to_string(), vec![OFFER.to_string()])]), replaced: None }, place);
}
