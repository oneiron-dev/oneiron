//! A recogniser behind the REAL pack `model-routing`: a filler of its port `model.slot`, as the fillers of that
//! pack's own tests are. It reads the tag slot's request (one message) and answers one span for every place the
//! text holds one of the names it knows, as a tagger answers its spans; it keeps one row for each request.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{CacheWindows, CallKind, Finish, Locality, Model, ModelHere, Offer, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal};
use pack_model_routing::{port, verbs};
use proofs_host::Vault;
use std::collections::BTreeMap;

pub const PACK: Name = Name::new("tagger");
const DESCRIBE: Name = Name::new("tagger.describe");
const SERVE: Name = Name::new("tagger.serve");
/// One row for each request the tagger was handed.
pub const CALLS: Name = Name::new("tagger.calls");
const ROWS: Name = Name::new("tagger.request_rows");
const MODEL: &str = "stand-in/tagger-v1";
const OFFER: &str = "offer-stand-in-tagger-v1";
/// The role the serving pack binds the purpose `tag` to.
const ROLE: &str = "extraction_encoder";
/// The names the recogniser knows, each with its label.
pub const KNOWN: [(&str, &str); 2] = [("quillfeather", "org"), ("zanzibar", "place")];

/// A word that makes the recogniser answer a span past the end of the text.
pub const OUT_OF_SHAPE: &str = "malformed-answer";

/// A word that makes the recogniser answer text that is not its spans form.
pub const UNREADABLE: &str = "unreadable-answer";

pub struct Tagger(Declaration);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(CALLS, CALLS, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let mut serve = VerbDecl::write(SERVE, form::SLOT_REQUEST, form::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[ROWS]).filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![VerbDecl::read(DESCRIBE, form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE), serve];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [DESCRIBE, SERVE].into_iter().collect();
    d.words.error_words = vec![Name::new("tagger.unreadable")];
    d
}

pub fn body() -> Tagger {
    Tagger(declaration())
}

/// The catalogue of the serving pack, put by the Owner at `place` through that pack's own verbs: one provider
/// (this filler), one model with one offer that is not paid, and the season that binds the tag slot's role.
pub fn catalogue_at(vault: &mut Vault, place: Place) {
    fn put<T: serde::Serialize>(vault: &mut Vault, verb: Name, row: &T, place: Place) {
        let args = postcard::to_allocvec(row).expect("plain data");
        let changed: RowsChanged = proofs_host::decode(&proofs_host::done(vault.call(None, verb.clone(), ActInput { args, ..ActInput::default() }, place), &verb).0);
        assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
    }
    let provider = Provider {
        name: "tagger".into(),
        filler: PACK,
        locality: Locality::ThirdParty,
        host: Some("tagger.example.com".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Tag, "stand-in.tag".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    put(vault, verbs::PROVIDER_PUT, &provider, place);
    let model = Model { id: MODEL.into(), kinds: vec![CallKind::Tag], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 1_000, prices: Prices::default(), descriptions: ["a tagger".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    put(vault, verbs::MODEL_PUT, &model, place);
    put(vault, verbs::OFFER_PUT, &Offer { name: OFFER.into(), model: MODEL.into(), provider: "tagger".into(), wire_model: MODEL.into(), kinds: vec![CallKind::Tag], paid: PaidBy::Free }, place);
    put(vault, verbs::SEASON_PUT, &Season { name: "latest".into(), roles: BTreeMap::from([(ROLE.to_string(), vec![OFFER.to_string()])]), replaced: None }, place);
}

fn unreadable() -> Refusal {
    Refusal::new(Name::new("tagger.unreadable"), "the tagger does not read its input")
}

impl CompiledBody for Tagger {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let done = |output: Vec<u8>, batch: Batch| Ok(Answer { output, batch, ..Answer::default() });
        if *name == DESCRIBE {
            let models = vec![ModelHere { model: MODEL.to_string(), ready: true, kinds: vec![CallKind::Tag] }];
            return done(postcard::to_allocvec(&SlotDescribed { models, serve_keeps_no_answer: true }).expect("plain data"), Batch::new());
        }
        let request: SlotRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
        let Some(Part::Text { text: sent, .. }) = request.messages.first().and_then(|message| message.parts.first()) else { return Err(unreadable()) };
        // The tag slot's request: the text of its one message.
        let asked: serde_json::Value = serde_json::from_str(sent).map_err(|_| unreadable())?;
        let text = asked["messages"][0]["text"].as_str().ok_or_else(unreadable)?;
        let lower = text.to_lowercase();
        let mut spans = Vec::new();
        for (known, label) in KNOWN {
            let mut from = 0;
            while let Some(at) = lower[from..].find(known) {
                spans.push(serde_json::json!({ "message": 0, "start": from + at, "end": from + at + known.len(), "label": label, "confidence": 0.9 }));
                from += at + known.len();
            }
        }
        // A text that holds this word is answered out of shape: a span that runs past the text.
        if lower.contains(OUT_OF_SHAPE) {
            spans.push(serde_json::json!({ "message": 0, "start": 0, "end": text.len() + 9, "label": "org", "confidence": 0.9 }));
        }
        let answer = if lower.contains(UNREADABLE) {
            "no spans in this answer".to_string()
        } else {
            serde_json::json!({ "spans": spans, "links": [] }).to_string()
        };
        let answered = SlotAnswer::Served { parts: vec![Part::Text { text: answer, signature: None }], terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } };
        let row = Draft::of(RowKey::new(CALLS, cx.act.to_stored().to_vec()), CALLS, cx.place, &(text.len() as u64));
        done(postcard::to_allocvec(&answered).expect("plain data"), Batch::new().put(row))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
