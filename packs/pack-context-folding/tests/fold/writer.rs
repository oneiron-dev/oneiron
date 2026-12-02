//! The writer's call against the REAL hub `model` (pack `model-routing`): a stand-in filler of its port
//! `model.slot` answers as a writer does (one JSON object for the span asked), and the epoch lands from the work.

use crate::set_up::{holding, home, log, run, vault_with};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use pack_context_folding::forms::{CompactArgs, CompactAsked, Window, WindowArgs};
use pack_context_folding::{kinds, verbs};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{CacheWindows, CallKind, Finish, InputUsage, Locality, Model, ModelHere, Offer, OutputUsage, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal, Usage};
use proofs_host::Vault;
use std::collections::BTreeMap;

const WRITER: &str = "writer";
const SUMMARY: &str = "Planned the heirloom tomato beds from the catalogue and the soil test.";

/// The stand-in writer: `describe` says its one model is ready; `serve` reads the span asked in the request (the
/// user message, JSON) and answers one JSON object for it, as the writer's instructions ask.
struct Writer(Declaration);

fn writer() -> (Declaration, Writer) {
    let (describe, serve) = (Name::new("writer.describe"), Name::new("writer.serve"));
    let mut d = Declaration::new(Name::new(WRITER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: Name::new("writer.calls"), guarded: false }];
    let mut entry = VerbDecl::write(serve.clone(), form::SLOT_REQUEST, form::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[Name::new("writer.calls")]).filling(pack_model_routing::port::SLOT, pack_model_routing::port::SERVE);
    entry.answer_not_kept = true;
    d.verbs = vec![VerbDecl::read(describe.clone(), form::NOTHING, form::SLOT_DESCRIBED).filling(pack_model_routing::port::SLOT, pack_model_routing::port::DESCRIBE), entry];
    d.ports_filled = vec![pack_model_routing::port::SLOT];
    d.grant_asked.powers = [describe, serve].into_iter().collect();
    d.words.error_words = vec![Name::new("writer.unreadable")];
    (d.clone(), Writer(d))
}

impl CompiledBody for Writer {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("writer.unreadable"), "the request does not read");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if name.as_str() == "writer.describe" {
            let here = SlotDescribed { models: vec![ModelHere { model: "writer-model".into(), ready: true, kinds: vec![CallKind::Generate] }], serve_keeps_no_answer: true };
            return Ok(Answer { output: postcard::to_allocvec(&here).unwrap(), ..Answer::default() });
        }
        let request: SlotRequest = postcard::from_bytes(&args).map_err(|_| unreadable())?;
        let asked = request.messages.last().and_then(|message| message.parts.iter().find_map(|part| if let Part::Text { text, .. } = part { Some(text.clone()) } else { None })).ok_or_else(unreadable)?;
        let asked: serde_json::Value = serde_json::from_str(&asked).map_err(|_| unreadable())?;
        let reply = serde_json::json!({ "from": asked["from"], "through": asked["through"], "summary": SUMMARY }).to_string();
        let usage = Usage { input: InputUsage { total: 12, cache_read: 0, cache_write: 0 }, output: OutputUsage { total: 5, text: 5, reasoning: 0 } };
        let served = SlotAnswer::Served { parts: vec![Part::Text { text: reply, signature: None }], terminal: Terminal { finish: Finish::Stop, usage: Some(usage), model_answered: None, partial: None } };
        Ok(Answer { output: postcard::to_allocvec(&served).unwrap(), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A vault with context folding, the hub, the stand-in writer, the catalogue that binds the role `compaction` to the
/// writer's free offer, and the Owner's row "reversible work never asks".
fn vault_with_a_writer() -> Vault {
    let (declaration, body) = writer();
    let first = [pack_model_routing::declaration(), declaration.clone()];
    let mut vault = vault_with(|build| build.with_pack(pack_model_routing::declaration(), pack_model_routing::body()).with_pack(declaration, body), &first);
    let place = home();
    let provider = Provider { name: WRITER.into(), filler: Name::new(WRITER), locality: Locality::ThirdParty, host: Some("writer.example.com".into()), base_path: "/v1".into(), login: None, codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]), requests_a_minute: 0, cache: CacheWindows::default(), prepaid: false, sends_output_cap: false, max_output_tokens: 0 };
    let model = Model { id: "family/writer".into(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 1_000, prices: Prices::default(), descriptions: ["a model".into(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    let offer = Offer { name: "offer-writer".into(), model: model.id.clone(), provider: WRITER.into(), wire_model: "writer-model".into(), kinds: vec![CallKind::Generate], paid: PaidBy::Free };
    let season = Season { name: "latest".into(), roles: BTreeMap::from([("compaction".to_string(), vec!["offer-writer".to_string()])]), replaced: None };
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::PROVIDER_PUT, &provider, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::MODEL_PUT, &model, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &offer, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::SEASON_PUT, &season, place);
    // The hub learns from the filler's own `describe` that its entry keeps no answer (its job, run here by hand).
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), place);
    vault.never_ask_for_reversible_work();
    vault
}

fn epochs(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == kinds::EPOCH).count();
    vault.reopen();
    rows
}

#[test]
fn fold_write_lands_the_epoch_and_its_stub_in_one_batch_and_the_window_names_the_epoch_by_key_and_version() {
    let mut vault = vault_with_a_writer();
    let texts = ["read the heirloom seed catalogue page by page and listed the tomato varieties to sow this spring", "ran the soil test of the three raised beds and noted acidity, nitrogen and drainage for each", "planned which variety goes in which bed by sun hours", "water the beds", "check the seedlings"];
    let turns = log(&mut vault, &texts, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: None }, home());
    let landed: Vec<_> = vault.ticks(6).into_iter().filter(|receipt| receipt.verb == verbs::WRITE && receipt.actor.kind == HolderKind::Pack).collect();
    assert_eq!(landed.len(), 1, "one try of the work: {landed:?}");
    assert_eq!(epochs(&mut vault), 1, "one epoch landed");
    let window: Window = vault.owner(verbs::WINDOW, &WindowArgs { run: run(), turns: turns.clone(), step: 5, used_tokens: 10, window_tokens: 1000 }, home());
    let epoch = window.epoch.clone().expect("the window names the standing epoch");
    assert_eq!((epoch.number, epoch.from, epoch.through, window.raw_from), (1, 0, 2, 3), "the span before the two hot steps; the raw tail starts after it: {window:?}");
    assert!(holding(&mut vault, SUMMARY.as_bytes()).iter().any(|table| table.starts_with("memory.document")), "the summary is the epoch's document");
    // An erase of one covered turn takes the epoch's words and the stub's.
    vault.erase(&turns[1], home());
    assert!(holding(&mut vault, SUMMARY.as_bytes()).is_empty(), "no stored row holds the summary after the erase: {:?}", holding(&mut vault, SUMMARY.as_bytes()));
}
