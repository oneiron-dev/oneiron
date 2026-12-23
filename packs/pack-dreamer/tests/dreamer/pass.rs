//! T10 and T11 of the model-call design through the real Gate and the REAL `model-routing` (its bind, its walk, its
//! free unkept attempt), with one stand-in: `wire`, a filler of `model.slot` inside the vault that answers with a
//! scripted reply and keeps the text of every request it was handed (as agent-loop's tests do). The pass, its reads,
//! its one ask and its one note are the pack's own. The day the real chat wire and the awaited send stand, the same
//! two sentences are proved against the loopback server in place of the stand-in.

use super::{home, scan};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_dreamer::{model, model_switch};
use pack_model_routing::forms::{CacheWindows, CallKind, Finish, Locality, Model, ModelHere, OfferRow, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal};
use proofs_host::{Build, Vault};
use std::collections::BTreeMap;

const WIRE: &str = "wire";
const REQUESTS: Name = Name::new("wire.requests");
const SENT: Name = Name::new("wire.sent");
const SLUG: &str = "offer-wire";
/// The words of the model's scripted reply: the note's lines.
const REPLY: &str = "curlew-line: the two rows speak of one person";

fn wire() -> Declaration {
    let mut d = Declaration::new(Name::new(WIRE), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(REQUESTS, REQUESTS, Shape::Table), KindDecl::new(SENT, SENT, Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("wire.request_rows"), guarded: false }];
    let mut serve = VerbDecl::write(Name::new("wire.serve"), pack_model_routing::forms::names::SLOT_REQUEST, pack_model_routing::forms::names::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[Name::new("wire.request_rows")])
        .filling(pack_model_routing::port::SLOT, pack_model_routing::port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![VerbDecl::read(Name::new("wire.describe"), pack_model_routing::forms::names::NOTHING, pack_model_routing::forms::names::SLOT_DESCRIBED).filling(pack_model_routing::port::SLOT, pack_model_routing::port::DESCRIBE), serve];
    d.ports_filled = vec![pack_model_routing::port::SLOT];
    d.grant_asked.powers = [Name::new("wire.describe"), Name::new("wire.serve")].into_iter().collect();
    d.words.error_words = vec![Name::new("wire.unreadable")];
    d
}

struct Wire(Declaration);

impl CompiledBody for Wire {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("wire.unreadable"), "the request does not read as the port's form");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| bad())?.args;
        if name.as_str() == "wire.describe" {
            let here = SlotDescribed { models: vec![ModelHere { model: "wire-model".to_string(), ready: true, kinds: vec![CallKind::Generate] }], serve_keeps_no_answer: true };
            return Ok(Answer { output: postcard::to_allocvec(&here).expect("plain data"), ..Answer::default() });
        }
        let key = RowKey::new(REQUESTS, b"count".to_vec());
        let before = view.get(&key);
        let count = before.as_ref().and_then(|row| row.read::<u64>()).unwrap_or(0) + 1;
        let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let request = postcard::from_bytes::<SlotRequest>(&args).map_err(|_| bad())?;
        let text: String = request.messages.iter().flat_map(|message| message.parts.iter()).filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n");
        let sent = RowKey::new(SENT, count.to_be_bytes().to_vec());
        let batch = Batch::new().expect(key.clone(), expected).put(Draft::of(key, REQUESTS, cx.place, &count)).expect(sent.clone(), Expected::Absent).put(Draft::of(sent, SENT, cx.place, &text));
        let reply = SlotAnswer::Served { parts: vec![Part::Text { text: REPLY.to_owned(), signature: None }], terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } };
        Ok(Answer { output: postcard::to_allocvec(&reply).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn put<T: serde::Serialize>(vault: &mut Vault, verb: Name, row: &T) {
    let changed: RowsChanged = vault.owner(verb, row, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

/// A rooted vault with model-routing, the stand-in filler and this pack, each installed with the core's verb; one
/// FREE offer of the switch's first model put by the Owner through model-routing's verbs and bound to the role named
/// as the switch's first position (the design's answer 5).
fn vault() -> Vault {
    let build = Build::default()
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(wire(), Wire(wire()))
        .with_pack(pack_dreamer::declaration(), pack_dreamer::body());
    let mut vault = Vault::open(build);
    for declaration in [pack_model_routing::declaration(), wire(), pack_dreamer::declaration()] {
        vault.install(&declaration);
    }
    let first = model::row(&model_switch::FIRST).expect("the first position has its row");
    let provider = Provider {
        name: WIRE.to_string(),
        filler: Name::new(WIRE),
        locality: Locality::OwnServer,
        host: Some("model.home.arpa".to_string()),
        base_path: "/v1".to_string(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model_row = Model {
        id: format!("family/{}", first.model),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: u64::from(first.context_tokens),
        max_output_tokens: u64::from(first.thought_budget_tokens + first.answer_tokens),
        prices: Prices::default(),
        descriptions: ["the Dreamer's model".to_string(), String::new(), String::new(), String::new()],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offer = OfferRow {
        name: SLUG.to_string(),
        model: model_row.id.clone(),
        provider: WIRE.to_string(),
        wire_model: "wire-model".to_string(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
        outside_agent: false,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    };
    let season = Season { name: "latest".to_string(), roles: BTreeMap::from([(model_switch::FIRST.as_str().to_string(), vec![SLUG.to_string()])]), replaced: None };
    put(&mut vault, pack_model_routing::verbs::PROVIDER_PUT, &provider);
    put(&mut vault, pack_model_routing::verbs::MODEL_PUT, &model_row);
    put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &offer);
    put(&mut vault, pack_model_routing::verbs::SEASON_PUT, &season);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), home());
    vault
}

/// The requests the stand-in filler was handed, each as the text the model was sent.
fn sent(vault: &mut Vault) -> Vec<String> {
    scan(vault).into_iter().filter(|(key, _)| key.table == SENT).filter_map(|(_, row)| row.read::<String>()).collect()
}
