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
use std::sync::{Arc, Mutex};

const WRITER: &str = "writer";
const SUMMARY: &str = "Planned the heirloom tomato beds from the catalogue and the soil test.";
const NOTE: &str = "keep the variety list";

/// The stand-in writer: `describe` says its one model is ready; `serve` reads the span asked in the request (the
/// user message, JSON) and answers one JSON object for it, as the writer's instructions ask. It keeps the note of
/// every request it served, in order.
struct Writer(Declaration, Replies, Heard);

/// The notes the stand-in writer was asked with, one per call.
type Heard = Arc<Mutex<Vec<String>>>;

/// How the stand-in writer replies.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Replies {
    /// A summary that passes the checks.
    Summary,
    /// A summary shorter than the checks' floor of 16 tokens, every time.
    TooShort,
    /// Too short for the first three calls (one fold's tries), then a summary that passes.
    TooShortThenSummary,
    /// The summary that passes, but without the pins it was asked to keep.
    DropsPins,
}

fn writer(replies: Replies, heard: Heard) -> (Declaration, Writer) {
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
    (d.clone(), Writer(d, replies, heard))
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
        // The agent's note reaches the writer: the summary is answered only to a request that carries one.
        let Some(note) = asked["note"].as_str() else {
            return Err(Refusal::new(Name::new("writer.unreadable"), "the request carries no note of the agent's"));
        };
        let calls = {
            let mut heard = self.2.lock().unwrap();
            heard.push(note.to_owned());
            heard.len()
        };
        // A writer keeps the request's pins word for word, as its instructions ask.
        let pins: Vec<&str> = asked["pins"].as_array().map(|pins| pins.iter().filter_map(serde_json::Value::as_str).collect()).unwrap_or_default();
        let summary = match self.1 {
            Replies::Summary => [SUMMARY].into_iter().chain(pins).collect::<Vec<_>>().join("\n"),
            Replies::TooShortThenSummary if calls > 3 => SUMMARY.to_string(),
            Replies::DropsPins => SUMMARY.to_string(),
            _ => "beds".to_string(),
        };
        let reply = serde_json::json!({ "from": asked["from"], "through": asked["through"], "summary": summary }).to_string();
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
fn vault_with_a_writer(replies: Replies) -> Vault {
    vault_with_a_writer_heard(replies).0
}

/// The same vault, with the notes the writer hears.
fn vault_with_a_writer_heard(replies: Replies) -> (Vault, Heard) {
    let (mut vault, heard) = vault_with_a_writer_that_asks(replies);
    vault.never_ask_for_reversible_work();
    (vault, heard)
}

/// The same vault under the default policy: the writer's call is held for the Owner's word.
fn vault_with_a_writer_that_asks(replies: Replies) -> (Vault, Heard) {
    let heard = Heard::default();
    let (declaration, body) = writer(replies, heard.clone());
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
    (vault, heard)
}

const TEXTS: [&str; 5] = ["read the heirloom seed catalogue page by page and listed the tomato varieties to sow this spring", "ran the soil test of the three raised beds and noted acidity, nitrogen and drainage for each", "planned which variety goes in which bed by sun hours", "water the beds", "check the seedlings"];

fn window_of(vault: &mut Vault, turns: &[core_pack_api::rows::store::RowKey]) -> Window {
    vault.owner(verbs::WINDOW, &WindowArgs { run: run(), turns: turns.to_vec(), step: 5, used_tokens: 10, window_tokens: 1000 }, home())
}

/// The tries of `fold.write` among these receipts (the pack's own; each try makes at most one writer's call).
fn tries_of_the_work(receipts: &[core_gate::types::Receipt]) -> usize {
    receipts.iter().filter(|receipt| receipt.verb == verbs::WRITE && receipt.actor.kind == HolderKind::Pack).count()
}

fn epochs(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == kinds::EPOCH).count();
    vault.reopen();
    rows
}

#[test]
fn fold_write_lands_the_epoch_and_its_stub_in_one_batch_and_the_window_names_the_epoch_by_key_and_version() {
    let mut vault = vault_with_a_writer(Replies::Summary);
    let texts = ["read the heirloom seed catalogue page by page and listed the tomato varieties to sow this spring", "ran the soil test of the three raised beds and noted acidity, nitrogen and drainage for each", "planned which variety goes in which bed by sun hours", "water the beds", "check the seedlings"];
    let turns = log(&mut vault, &texts, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let landed: Vec<_> = vault.ticks(6).into_iter().filter(|receipt| receipt.verb == verbs::WRITE && receipt.actor.kind == HolderKind::Pack).collect();
    assert_eq!(landed.len(), 2, "two tries of the work: the landing, then the owed board fold: {landed:?}");
    assert_eq!(epochs(&mut vault), 1, "one epoch landed");
    let window: Window = vault.owner(verbs::WINDOW, &WindowArgs { run: run(), turns: turns.clone(), step: 5, used_tokens: 10, window_tokens: 1000 }, home());
    let epoch = window.epoch.clone().expect("the window names the standing epoch");
    assert_eq!((epoch.number, epoch.from, epoch.through, window.raw_from), (1, 0, 2, 3), "the span before the two hot steps; the raw tail starts after it: {window:?}");
    assert_eq!(holding(&mut vault, SUMMARY.as_bytes()), vec!["memory.document (memory.document_edit)".to_string()], "the summary's one copy is the epoch's document");
    let [stub] = window.stubs.as_slice() else { panic!("one stub: {window:?}") };
    assert!(stub.text.as_deref().is_some_and(|text| text.contains(SUMMARY)), "the stub renders the summary from it: {stub:?}");
    let listed: pack_context_folding::forms::FoldList = vault.owner(verbs::LIST, &pack_context_folding::forms::ListArgs { run: run() }, home());
    assert_eq!(listed.folds.iter().filter_map(|line| line.epoch.clone()).collect::<Vec<_>>(), vec![epoch.clone()], "the list names the same epoch, version and all");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::PENDING), 0, "the ask went with the landing");
    // An erase of one covered turn takes the epoch's words and the stub's.
    vault.erase(&turns[1], home());
    assert!(holding(&mut vault, SUMMARY.as_bytes()).is_empty(), "no stored row holds the summary after the erase: {:?}", holding(&mut vault, SUMMARY.as_bytes()));
}

/// Turns that come after the first five, long enough that a summary of three of them fits its budget.
const MORE: [&str; 5] = ["sowed the first tray of heirloom tomato seeds under the grow light and labelled each cell by its variety name", "moved the seedlings of the first tray to the cold frame for an afternoon to harden them before the beds", "staked the tallest of the hardened seedlings in the first raised bed and watered them in with the rain barrel", "check the cold frame", "close the cold frame"];

/// The run's epochs as the Owner lists them: (number, from, through).
fn epoch_spans(vault: &mut Vault) -> Vec<(u64, u64, u64)> {
    let listed: pack_context_folding::forms::FoldList = vault.owner(verbs::LIST, &pack_context_folding::forms::ListArgs { run: run() }, home());
    listed.folds.iter().filter_map(|line| line.epoch.as_ref().map(|epoch| (epoch.number, epoch.from, epoch.through))).collect()
}

/// One fold in flight, not one fold ever (old `compaction/driver/mod.rs` 609 to 615): a run folds again after a fold landed.
#[test]
fn one_run_folds_twice_one_fold_after_the_other_the_second_epoch_past_the_first() {
    let mut vault = vault_with_a_writer(Replies::Summary);
    let mut turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    turns.extend(log(&mut vault, &MORE, home()));
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 2), (2, 3, 7)], "a second epoch past the first, before the hot tail");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::PENDING), 0, "both asks were answered");
}

/// An erase that takes an epoch does not end the run's folding: the next ask folds its span again (the epoch's
/// key is the fold's own, never one an erase shut), and no ask stays in flight.
#[test]
fn after_an_erase_took_its_epoch_a_run_folds_its_span_again_at_the_next_ask() {
    let (mut vault, heard) = vault_with_a_writer_heard(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    vault.erase(&turns[1], home());
    assert_eq!(epochs(&mut vault), 0, "the erase took the epoch");
    // The same span t0–t2 again, over the turns the log holds now (the erased turn's place taken by later ones).
    let later = log(&mut vault, &MORE[..2], home());
    let kept = vec![turns[0].clone(), later[0].clone(), later[1].clone(), turns[3].clone(), turns[4].clone()];
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: kept, note: Some(NOTE.into()) }, home());
    let (_, refusals) = vault.ticks_and_refusals(6);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 2)], "the span folded again: {refusals:?}, writer heard {}", heard.lock().unwrap().len());
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::PENDING), 0, "no ask stays in flight");
}

/// A fold given up (`fold.kept_raw`) does not end the run's folding: its next ask owes a new piece of work.
#[test]
fn a_run_whose_fold_ended_kept_raw_folds_again_at_its_next_ask() {
    let mut vault = vault_with_a_writer(Replies::TooShortThenSummary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    assert_eq!(tries_of_the_work(&vault.ticks(10)), 3, "three tries, then the work ends kept raw");
    assert_eq!(epochs(&mut vault), 0, "no epoch after the give-up");
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 2)], "the next ask folded the span");
}

/// A row of Memory that is not a turn of a log: an entity the Owner puts at home.
fn not_a_turn(vault: &mut Vault) -> core_pack_api::rows::store::RowKey {
    use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput};
    let input = PutEntityInput { kind: Name::new("memory.contact"), origin: b"contact one".to_vec(), label: "a neighbour who lends tools".into(), fields: Default::default(), level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&input).expect("encodes"), ..ActInput::default() };
    proofs_host::decode(&proofs_host::done(vault.owner_frame(PUT_ENTITY, frame, home()), &PUT_ENTITY).0)
}

/// The in-flight mark does not outlive the work (second reading, HIGH): a try that cannot read a turn of its span
/// ends the work given up `fold.input_unreadable` and answers its ask, so the next ask, over turns that read, folds.
#[test]
fn a_try_that_cannot_read_a_turn_of_its_span_gives_up_and_the_next_ask_folds() {
    let mut vault = vault_with_a_writer(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let mut other = turns.clone();
    other[1] = not_a_turn(&mut vault);
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: other, note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    assert_eq!(epochs(&mut vault), 0, "no epoch over a span with a row that is not a turn");
    let tables = vault.tables_holding(b"fold.input_unreadable");
    vault.reopen();
    assert!(tables.iter().any(|table| table == "run.work (run.work)"), "the work ended given up fold.input_unreadable: {tables:?}");
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 2)], "the next ask folded the span");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::PENDING), 0, "no ask stays in flight");
}

/// The note does not outlive its row (second reading, MED): the ask's row is written from every turn it was asked
/// on, so an erase of one in the hot tail, outside the span, takes it; the try then gives up `fold.source_gone`
/// before the writer's call: no request leaves with the note, and nothing is written.
#[test]
fn after_an_erase_of_an_asked_on_turn_in_the_hot_tail_no_request_leaves_and_nothing_is_written() {
    let (mut vault, heard) = vault_with_a_writer_heard(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.erase_confirmed(&turns[4], home());
    let _ = vault.ticks_and_refusals(6);
    assert!(heard.lock().unwrap().is_empty(), "no request left with the note of an erased ask: {:?}", heard.lock().unwrap());
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    let tables = vault.tables_holding(b"fold.source_gone");
    vault.reopen();
    assert!(tables.iter().any(|table| table == "run.work (run.work)"), "the work ended given up fold.source_gone: {tables:?}");
}

/// An ask made while a fold is in flight is not lost: the landing deletes only the asks its span answered, and the
/// longer span is folded next, with the later ask's own note (the order of the fold in flight holds the first note).
#[test]
fn an_ask_made_while_a_fold_is_in_flight_is_folded_next_with_its_own_note() {
    const OTHER: &str = "and the hardening dates";
    let (mut vault, heard) = vault_with_a_writer_heard(Replies::Summary);
    let mut turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    turns.extend(log(&mut vault, &MORE, home()));
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(OTHER.into()) }, home());
    vault.ticks(12);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 2), (2, 3, 7)], "the first span, then the longer one");
    assert_eq!(*heard.lock().unwrap(), vec![NOTE.to_string(), OTHER.to_string()], "one writer's call each, each with its own ask's note");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::PENDING), 0, "both asks were answered");
}

/// The ask owed next at a landing is held to the epoch that just landed (second reading, MED): an ask made while
/// the fold was in flight, whose list names other turns at the landed span, is not owed; it waits, and no epoch
/// lands from a list that disagrees with the log.
#[test]
fn an_ask_made_in_flight_whose_turns_at_the_landed_span_are_others_is_not_folded_next_and_waits() {
    let mut vault = vault_with_a_writer(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let mut other = turns.clone();
    other[1] = log(&mut vault, &["a turn of another log"], home()).remove(0);
    other.extend(log(&mut vault, &MORE, home()));
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: other, note: Some(NOTE.into()) }, home());
    vault.ticks(12);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 2)], "only the first span landed");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::PENDING), 1, "the second ask waits");
}

/// What this proves, through the base host under the default policy: the writer's call is held for the Owner's word
/// (asked, not refused: `gate.named_row_not_seen` would be the word of a named row the work's view does not give),
/// and with a turn of the span erased before the yes no request leaves, no epoch lands and the ask is answered (no
/// ask stays in flight). It passes without `ActInput::binds` too (the core ends a held act on an erase of a row its
/// body read), so it does NOT prove the binds rule of 03:45: the named rows are proved by the test below.
#[test]
fn a_held_writers_call_is_asked_and_after_an_erase_before_the_yes_sends_no_request_and_answers_its_ask() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().all(|refusal| refusal.word.as_str() == "gate.work_entry_guarded"), "the call naming its turns is asked, not refused: {refusals:?}");
    assert_eq!(vault.open_asks().len(), 1, "the writer's call waits for the Owner's word");
    vault.erase_confirmed(&turns[1], home());
    vault.answer_the_one_open_ask();
    let _ = vault.ticks_and_refusals(8);
    assert!(heard.lock().unwrap().is_empty(), "no request left with a turn erased since the ask: {:?}", heard.lock().unwrap());
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::PENDING), 0, "the ask is answered: none stays in flight");
}

/// The pack's rows in `table`, by key.
fn keys_in(vault: &mut Vault, table: &Name) -> Vec<core_pack_api::rows::store::RowKey> {
    let keys = vault.stored_rows().into_iter().filter(|(_, row)| &row.kind == table).map(|(key, _)| key).collect();
    vault.reopen();
    keys
}

/// The rows the one open ask names, by key, with whose view froze each.
fn named_by_the_open_ask(vault: &mut Vault) -> Vec<(core_pack_api::rows::store::RowKey, Option<Name>, bool)> {
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1, "one open ask: {asks:?}");
    let mut named: Vec<_> = asks[0].named.iter().map(|row| (row.key.clone(), row.through.clone(), row.shown.is_some())).collect();
    named.sort();
    named
}

/// Under the default policy the work's act `fold.land` (the pack's own reversible work) is asked first: its ask names
/// no row and no money. The Owner says yes; the act runs and its writer's call is held for the second ask.
fn yes_to_the_land_act(vault: &mut Vault) {
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1, "the land act's ask: {asks:?}");
    assert!(asks[0].named.is_empty(), "the land act's ask names no row: {asks:?}");
    vault.answer_the_one_open_ask();
    let _ = vault.ticks_and_refusals(4);
}

/// The hub's fill turn at `place`, as the hub's names page spells its key.
fn fill_turn_at(place: &core_pack_api::rows::scope::Place) -> core_pack_api::rows::store::RowKey {
    core_pack_api::rows::store::RowKey::new(Name::new("model.fill"), postcard::to_allocvec(place).expect("plain data"))
}

/// The Owner's own call of the hub at home (a walk at the run's place).
fn the_owners_own_call_at_home(vault: &mut Vault) {
    use pack_model_routing::forms as hub;
    let request = serde_json::json!({ "from": 0, "through": 0, "pins": [], "note": "the Owner's own question" }).to_string();
    let asked = hub::CallAsked { bind: hub::Bind::Role("compaction".into()), messages: vec![hub::Message { role: hub::Role::User, parts: vec![Part::Text { text: request, signature: None }] }], tools: Vec::new(), params: BTreeMap::new(), schema: None, deadline: None, nobody_waits: false, voice: None };
    let _: hub::CallAnswered = vault.owner(pack_model_routing::verbs::GENERATE, &asked, home());
}

/// THE DEFAULT POLICY (the reading's HIGH): no paid request leaves whose answer nobody receives. The work's try
/// makes no held call; its act `fold.land` makes the writer's call and waits on it. The Owner is asked twice: first
/// for the land act (the pack's own reversible work; its ask names nothing), then for the writer's paid call, whose
/// ask names EVERY row its request is made from (the chief's rule of 03:45; landing 70): the span's turns and the
/// ask's own row (`fold.pending`), each at the version this body's view gave, and the hub's fill turn, frozen through
/// the hub's view. After the second yes ONE request is heard at the hub's stand-in, the land act receives its
/// unkept answer, and the epoch lands; no third ask opens for the writer.
#[test]
fn under_the_default_policy_the_writers_paid_call_is_asked_once_heard_once_and_its_answer_lands_the_epoch() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    // A walk at home first: the fill turn stands at the ask, so the ask shows it frozen through the hub's view.
    the_owners_own_call_at_home(&mut vault);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    assert_eq!(heard.lock().unwrap().len(), 1, "no request before the Owner's word");
    yes_to_the_land_act(&mut vault);
    assert_eq!(heard.lock().unwrap().len(), 1, "no request before the yes to the paid call");
    let ask_rows = keys_in(&mut vault, &kinds::PENDING);
    assert_eq!(ask_rows.len(), 1, "one ask in flight");
    let named = named_by_the_open_ask(&mut vault);
    let mut expected: Vec<_> = turns[..3].iter().chain(&ask_rows).map(|key| (key.clone(), None, true)).collect();
    expected.push((fill_turn_at(&home()), Some(Name::new("model")), false));
    expected.sort();
    assert_eq!(named, expected, "the ask shows the span's turns and the ask's row at the versions shown, and the hub's fill turn");
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert_eq!(heard.lock().unwrap().len(), 2, "the Owner's own call, and ONE paid request under the yes: {refusals:?}");
    assert_eq!(epochs(&mut vault), 1, "the land act received the unkept answer and the epoch landed");
    assert!(vault.open_asks().iter().all(|ask| ask.named.iter().all(|row| row.key.table != kinds::PENDING)), "no second ask for the writer's call: {:?}", vault.open_asks());
}

/// The ask's own row erased between the ask and the yes (an erase of a turn in the hot tail it was asked on takes
/// it; no turn of the span changes): the held call, which names that row, ends with it, so the Owner's ask closes
/// with no yes to give; no request leaves, no epoch lands, no ask stays in flight and none opens again. (Without the
/// row in `binds` the core's rule on the rows a body read ended the call too; the name is what the ask shows.)
#[test]
fn a_held_writers_call_whose_asks_row_is_erased_before_the_yes_sends_no_request_and_lands_nothing() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    let ask_rows = keys_in(&mut vault, &kinds::PENDING);
    assert!(named_by_the_open_ask(&mut vault).iter().any(|(key, _, _)| key == &ask_rows[0]), "the held call names the ask's row");
    vault.erase_confirmed(&turns[4], home());
    let _ = vault.ticks_and_refusals(6);
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::PENDING), 0, "the erase took the ask's row: no ask stays in flight");
    assert!(vault.open_asks().is_empty(), "the held call ended with its named row: no yes is left to give: {:?}", vault.open_asks());
    let _ = vault.ticks_and_refusals(8);
    assert!(heard.lock().unwrap().is_empty(), "no request left with the ask's row erased since the ask: {:?}", heard.lock().unwrap());
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    assert!(vault.open_asks().is_empty(), "no ask opened again: {:?}", vault.open_asks());
}

/// Another model call at the run's place between the ask and the yes, where the fill turn already stands (a walk
/// ran there before the ask): the walk puts no turn again, the named rows stand as shown, and the one yes serves
/// the writer's call with no second ask. (Where no turn stood at the ask, the first walk puts it: see the test
/// below.)
#[test]
fn another_model_call_at_the_place_between_the_ask_and_the_yes_where_the_fill_turn_stands_leaves_one_yes_serving() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    the_owners_own_call_at_home(&mut vault);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    assert_eq!(vault.open_asks().len(), 1, "the writer's call waits for the Owner's word");
    the_owners_own_call_at_home(&mut vault);
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert_eq!(heard.lock().unwrap().len(), 3, "two calls of the Owner's own, and the writer's call under the one yes: {refusals:?}");
    assert!(vault.open_asks().is_empty(), "no second ask opened: {:?}", vault.open_asks());
}

/// A held writer's call names the hub's fill turn; the first walk at the place puts that turn while the call waits,
/// so the Gate ends the call `gate.envelope_changed` and NO request leaves. UNDER THE DEFAULT POLICY (the Owner said
/// yes to the land act and to the call) the land act that waited is told the call is not at hand and gives the fold
/// up `fold.writer_unreachable`, its ask answered: nothing landed and nothing was paid. The fold lands at the agent's
/// next ask ONLY under the Owner's row "reversible work never asks" (switched here with the Owner's own verb):
/// there the new fold asks nobody and lands, and the core's later tries of the ended work send nothing more.
#[test]
fn a_held_writers_call_the_gate_ended_sends_no_request_and_the_next_ask_lands_under_the_owners_row() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    assert_eq!(vault.open_asks().len(), 1, "the writer's call waits for the Owner's word");
    // The Owner's own call of the hub at home: the first walk there puts the fill turn.
    the_owners_own_call_at_home(&mut vault);
    vault.answer_the_one_open_ask();
    let _ = vault.ticks_and_refusals(8);
    let ended = vault.tables_holding(b"gate.envelope_changed");
    vault.reopen();
    assert!(ended.iter().any(|table| table == "gate.receipt (gate.receipt)"), "the held call ended by its named row: {ended:?}");
    assert_eq!(heard.lock().unwrap().len(), 1, "only the Owner's own call: the yes sent no request");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::PENDING), 0, "the land act gave the fold up and answered its ask");
    assert!(!vault.tables_holding(b"fold.writer_unreachable").is_empty(), "given up by name");
    vault.reopen();
    assert_eq!(epochs(&mut vault), 0, "nothing landed");
    assert!(vault.open_asks().is_empty(), "no ask stays open: {:?}", vault.open_asks());
    vault.never_ask_for_reversible_work();
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(8);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 2)], "the agent's next ask landed the fold under the Owner's row");
    let _ = vault.tick_after(61_000);
    let _ = vault.ticks_and_refusals(8);
    assert!(vault.open_asks().is_empty(), "no ask opened again");
    assert_eq!(heard.lock().unwrap().len(), 2, "the Owner's own call and the fold's: the ended work sent nothing more");
}

/// A turn of the span CHANGED between the ask and the yes (the core's `memory.redact` changes the record in place, it
/// is not erased): the writer's held call names that turn at the version shown, so the Gate ends it and its ask goes.
/// Nothing is heard at the hub, no epoch lands, and the Owner's ask goes; the core's later try sends nothing and asks
/// nobody. NOT proved here (found by this door, NOTES.md): the run's `fold.pending` ask stays in flight after it.
#[test]
fn a_turn_of_the_span_redacted_between_the_ask_and_the_yes_sends_no_request_and_lands_nothing() {
    use core_gate::core_body::part_a::memory::{REDACT, Redaction};
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    assert!(named_by_the_open_ask(&mut vault).iter().any(|(key, _, _)| key == &turns[1]), "the held call names the turn");
    let redaction = Redaction { key: turns[1].clone(), text: "taken back".into() };
    let redacted = vault.owner_frame(REDACT, ActInput { place: Some(home()), args: postcard::to_allocvec(&redaction).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(redacted, &REDACT);
    let _ = vault.confirm_every_open_ask();
    let _ = vault.ticks_and_refusals(8);
    assert!(heard.lock().unwrap().is_empty(), "no request left with a turn changed since the ask: {:?}", heard.lock().unwrap());
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    assert!(vault.open_asks().is_empty(), "the Owner's ask went with the change: no yes is left to give: {:?}", vault.open_asks());
    let _ = vault.tick_after(61_000);
    let _ = vault.ticks_and_refusals(8);
    assert!(heard.lock().unwrap().is_empty(), "the core's later try sent nothing either");
    assert!(vault.open_asks().is_empty(), "and opened no ask again: {:?}", vault.open_asks());
}

/// Until talk reads the log (G82): an ask whose list of turns does not begin with what the standing epoch was
/// written from is refused `fold.stale_request`, and an ask that names no turn `fold.input_unreadable`.
#[test]
fn an_ask_whose_turns_do_not_begin_with_the_standing_epochs_sources_or_name_none_is_refused() {
    let mut vault = vault_with_a_writer(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    let mut other = turns.clone();
    other[1] = log(&mut vault, &["a turn of another log"], home()).remove(0);
    other.extend(log(&mut vault, &MORE, home()));
    let stale = proofs_host::refused(vault.owner_answer(verbs::COMPACT, &CompactArgs { run: run(), turns: other, note: Some(NOTE.into()) }, home()));
    assert_eq!(stale.word.as_str(), "fold.stale_request", "{stale}");
    let empty = proofs_host::refused(vault.owner_answer(verbs::COMPACT, &CompactArgs { run: run(), turns: Vec::new(), note: None }, home()));
    assert_eq!(empty.word.as_str(), "fold.input_unreadable", "{empty}");
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 2)], "nothing more folded");
}

/// Sentence 4.
#[test]
fn after_a_close_a_reopen_and_a_tick_fold_window_names_the_same_epoch_and_no_second_epoch_stands_for_the_span() {
    let mut vault = vault_with_a_writer(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    let before = window_of(&mut vault, &turns).epoch.expect("an epoch stands");
    vault.reopen();
    vault.ticks(3);
    // The same ask again: the span past the standing epoch is the hot tail, so no work is owed.
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    assert_eq!(window_of(&mut vault, &turns).epoch, Some(before), "the same epoch, by key and version");
    assert_eq!(epochs(&mut vault), 1, "no second epoch for the span");
}

/// Sentence 5, on the epoch and a search of its words.
#[test]
fn a_reader_who_may_not_read_one_turn_of_the_span_gets_neither_the_epoch_nor_a_hit_on_its_words_and_reads_the_raw_turns() {
    use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
    let mut vault = vault_with_a_writer(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    let epoch = window_of(&mut vault, &turns).epoch.expect("the Owner is shown the epoch");
    let query = SearchQuery { words: Some("heirloom".into()), vector: None, tables: vec![TABLE_ENTITY], limit: 0 };
    let found: Vec<SearchHit> = vault.owner(SEARCH, &query, home());
    assert!(found.iter().any(|hit| hit.key == epoch.key), "the Owner's search finds the epoch by a word of its summary: a search that can see");
    // A member of another world, who holds the powers there and is shown no turn of this log.
    let away = vault.let_in("Ada", Some(crate::set_up::elsewhere()));
    let args = WindowArgs { run: run(), turns: turns.clone(), step: 5, used_tokens: 10, window_tokens: 1000 };
    let seen: Window = postcard::from_bytes(&proofs_host::done(vault.call_as(&away.key, verbs::WINDOW, &args, crate::set_up::elsewhere()), &verbs::WINDOW).0).expect("a window");
    assert!(seen.epoch.is_none() && seen.stubs.is_empty() && seen.raw_from == 0, "no epoch and no stub; the raw tail from t0: {seen:?}");
    let hits: Vec<SearchHit> = postcard::from_bytes(&proofs_host::done(vault.call_as(&away.key, SEARCH, &query, crate::set_up::elsewhere()), &SEARCH).0).expect("hits");
    assert!(hits.iter().all(|hit| hit.key != epoch.key), "and no hit on its words: {:?}", hits.iter().map(|hit| &hit.key).collect::<Vec<_>>());
}

/// Sentence 5, the epoch by the source rule: the reader is AT HOME, where the epoch is, and one turn of the span is
/// in a world it is not let into (as tests/fold/gate.rs does for the stub). Its window names no epoch and its search
/// finds no hit on the summary's words. The control: the same reader at the same place, with every turn of the span
/// at home, is shown the epoch and finds it. The epoch is written from its turns (`written_from`), so Memory judges it.
#[test]
fn a_reader_at_home_who_may_not_read_one_turn_of_the_span_is_shown_no_epoch_and_no_hit_on_its_words() {
    use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
    use crate::set_up::{elsewhere, turn};
    let query = SearchQuery { words: Some("heirloom".into()), vector: None, tables: vec![TABLE_ENTITY], limit: 0 };
    let args = |turns: &[core_pack_api::rows::store::RowKey]| WindowArgs { run: run(), turns: turns.to_vec(), step: 5, used_tokens: 10, window_tokens: 1000 };
    for turn_one_at in [home(), elsewhere()] {
        let mut vault = vault_with_a_writer(Replies::Summary);
        let reader = vault.let_in("Ada", Some(home()));
        let turns = vec![turn(&mut vault, TEXTS[0], home()), turn(&mut vault, TEXTS[1], turn_one_at), turn(&mut vault, TEXTS[2], home()), turn(&mut vault, TEXTS[3], home()), turn(&mut vault, TEXTS[4], home())];
        let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
        vault.ticks(6);
        let epoch = window_of(&mut vault, &turns).epoch.expect("the Owner is shown the epoch");
        let seen: Window = postcard::from_bytes(&proofs_host::done(vault.call_as(&reader.key, verbs::WINDOW, &args(&turns), home()), &verbs::WINDOW).0).expect("a window");
        let hits: Vec<SearchHit> = postcard::from_bytes(&proofs_host::done(vault.call_as(&reader.key, SEARCH, &query, home()), &SEARCH).0).expect("hits");
        let hit = hits.iter().any(|hit| hit.key == epoch.key);
        if turn_one_at == home() {
            assert!(seen.epoch.as_ref() == Some(&epoch) && hit, "the control: a reader of every turn is shown the epoch and finds it: {seen:?}");
        } else {
            assert!(seen.epoch.is_none() && seen.stubs.is_empty() && seen.raw_from == 0, "no epoch and no stub at home: {seen:?}");
            assert!(!hit, "and no hit on its words at home: {:?}", hits.iter().map(|hit| &hit.key).collect::<Vec<_>>());
        }
    }
}

/// Sentence 7, without money (the writer here is a free offer: a paid one is MW-1).
#[test]
fn after_fold_tries_failed_summaries_no_further_call_is_made_the_raw_window_stays_with_fold_kept_raw_and_nothing_is_dropped() {
    let mut vault = vault_with_a_writer(Replies::TooShort);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let receipts = vault.ticks(10);
    assert_eq!(tries_of_the_work(&receipts), 3, "three tries, each with one writer's call");
    assert_eq!(tries_of_the_work(&vault.ticks(4)), 0, "and no further one");
    let tables = vault.tables_holding(b"fold.kept_raw");
    vault.reopen();
    assert!(tables.iter().any(|table| table == "run.work (run.work)"), "the work ended fold.kept_raw: {tables:?}");
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    let window = window_of(&mut vault, &turns);
    assert!(window.epoch.is_none() && window.raw_from == 0 && window.stubs.is_empty(), "the raw window stays");
    assert_eq!(crate::set_up::log_bytes(&mut vault, &turns).len(), 5, "and every turn of the log is there");
}

/// Sentence 3, the board's clause. After the landing the work makes its one owed call of `board.frame.fold` for the
/// asker's frames of the folded turns, in a try after the epoch's own commit (CHOICE[FOLD-12]). Under the Owner's
/// standing row "reversible work never asks" the fold goes; under the default policy it is held for him (the
/// board's G10, NOT PASSED in NOTES.md).
#[test]
fn after_the_owed_board_fold_the_board_refuses_the_folded_turns_frame_and_no_second_epoch_is_written() {
    use pack_context_board::forms as board;
    let mut vault = vault_with_a_writer(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    // A pending mark of the hot tail gives the section FOLDS a row, so the board keeps a frame for turn 1.
    let _ = crate::set_up::marked(&mut vault, &crate::set_up::mark(&turns, 4, 4, None, "the newest turn", 5), home());
    let step = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("fold.real_vault_test"), &[b"step of turn one"]);
    let of_turn = board::BuildArgs { run: run(), step, turn: Some(turns[1].clone()), part: board::Part::State, message: None, budget_tokens: None, base: None, filler: Some(pack_context_folding::PACK) };
    let kept: board::Frame = vault.owner(pack_context_board::verbs::FRAME_BUILD, &of_turn, home());
    let before: board::Frame = vault.owner(pack_context_board::verbs::FRAME_READ, &board::FrameRef { run: run(), frame: kept.frame.expect("a kept frame") }, home());
    assert_eq!(before, kept, "before the fold the frame reads back whole");
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(8);
    assert_eq!(epochs(&mut vault), 1, "the epoch landed once, and no try wrote a second");
    let beyond = proofs_host::refused(vault.owner_answer(pack_context_board::verbs::FRAME_READ, &board::FrameRef { run: run(), frame: kept.frame.expect("a kept frame") }, home()));
    assert_eq!(beyond.word.as_str(), "board.beyond_fold", "the board refuses the folded turn's frame: {beyond}");
}

/// The board folds at most 256 turns a call (shared/names/context-board.md): an epoch over 257 turns sends its owed
/// `board.frame.fold` in pieces, one try each, and every folded turn's kept frame is folded, the last piece's too.
#[test]
fn an_epoch_over_257_turns_folds_the_kept_frame_of_every_folded_turn_in_pieces_of_at_most_256() {
    use pack_context_board::forms as board;
    let mut vault = vault_with_a_writer(Replies::Summary);
    let texts: Vec<String> = (0..259).map(|turn| format!("turn {turn}: watered and weeded the heirloom tomato beds and noted how each seedling grew")).collect();
    let turns = log(&mut vault, &texts.iter().map(String::as_str).collect::<Vec<_>>(), home());
    let _ = crate::set_up::marked(&mut vault, &crate::set_up::mark(&turns, 258, 258, None, "the newest turn", 259), home());
    let mut frames = Vec::new();
    for at in [0usize, 256] {
        let step = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("fold.real_vault_test"), &[b"step", &at.to_be_bytes()]);
        let of_turn = board::BuildArgs { run: run(), step, turn: Some(turns[at].clone()), part: board::Part::State, message: None, budget_tokens: None, base: None, filler: Some(pack_context_folding::PACK) };
        let kept: board::Frame = vault.owner(pack_context_board::verbs::FRAME_BUILD, &of_turn, home());
        frames.push(kept.frame.expect("a kept frame"));
    }
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(8);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 256)], "one epoch of 257 turns");
    for frame in frames {
        let beyond = proofs_host::refused(vault.owner_answer(pack_context_board::verbs::FRAME_READ, &board::FrameRef { run: run(), frame }, home()));
        assert_eq!(beyond.word.as_str(), "board.beyond_fold", "the board refuses the folded turn's frame: {beyond}");
    }
}

/// The pins (old `compaction/gate.rs`, "every verbatim pin survives"): a failed turn's first console line goes to
/// the writer as a pin, a summary that keeps it lands with it, and one that drops it fails until `fold.kept_raw`.
#[test]
fn a_failed_turns_line_is_a_pin_the_writer_is_asked_to_keep_and_a_summary_that_drops_it_does_not_land() {
    const FAILED: &str = "Host bridge call failed: the soil sensor of bed two timed out";
    for replies in [Replies::Summary, Replies::DropsPins] {
        let mut vault = vault_with_a_writer(replies);
        let failed = format!("{}\n{FAILED}\nretried the reading by hand", TEXTS[1]);
        let texts: Vec<&str> = [TEXTS[0], failed.as_str(), TEXTS[2], TEXTS[3], TEXTS[4]].into_iter().chain(MORE).collect();
        let turns = log(&mut vault, &texts, home());
        let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
        let receipts = vault.ticks(10);
        if replies == Replies::Summary {
            assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 7)], "the summary keeping the pin landed");
            assert!(holding(&mut vault, FAILED.as_bytes()).contains(&"memory.document (memory.document_edit)".to_string()), "the epoch's words keep the failure line");
        } else {
            assert_eq!(tries_of_the_work(&receipts), 3, "every try's summary dropped the pin");
            assert_eq!(epochs(&mut vault), 0, "no epoch without the pin");
        }
    }
}

/// The cut (old `engine_executor/compaction.rs` `step_pins`, `window_pins`, and `compaction_host/pending.rs`): a
/// pin is never shortened, so a window whose pins do not fit the summary's budget (the share of the whole span read)
/// ends before the step whose pin overflows it, and the steps before land. The cut is never zero steps (third
/// reading, HIGH): the next fold begins with that step, whose pin alone passes its span's budget; it is folded alone
/// with the summary's budget raised by its pins' lines, and a second epoch lands.
#[test]
fn a_step_whose_failure_line_overflows_the_summarys_budget_ends_the_span_before_it_and_the_next_fold_lands_it() {
    let mut vault = vault_with_a_writer(Replies::Summary);
    // A long failure line of distinct words (a line that repeats a phrase back to back fails the summary's own screen).
    let silent: Vec<String> = (1..=60).map(|probe| format!("probe{probe}")).collect();
    let failed = format!("{}\nHost bridge call failed: no answer from {}\nretried the reading by hand and wrote the moisture down", TEXTS[2], silent.join(" "));
    let texts: Vec<&str> = [TEXTS[0], TEXTS[1], TEXTS[2], MORE[0], MORE[1], failed.as_str(), MORE[2], MORE[3], MORE[4], TEXTS[4]].into_iter().collect();
    let turns = log(&mut vault, &texts, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(10);
    assert_eq!(epoch_spans(&mut vault).first(), Some(&(1, 0, 4)), "the span ended before the step whose pin overflows the budget");
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    vault.ticks(10);
    assert_eq!(epoch_spans(&mut vault).get(1), Some(&(2, 5, 5)), "the step whose pin passes its span's budget lands alone, never a cut of zero steps");
}

/// (the reading's LOW, owed_fold.rs 225 to 266) The writer's held call names every turn of the span READ, the turns
/// past the cut too: the budget its request carries is the share of all of them. The ask shows turns t0 to t7 (the
/// span before the hot tail), though the request folds t0 to t4 only; no turn of the hot tail is named.
#[test]
fn a_held_writers_call_names_the_turns_past_the_cut_its_budget_was_read_from() {
    let (mut vault, _heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let silent: Vec<String> = (1..=60).map(|probe| format!("probe{probe}")).collect();
    let failed = format!("{}\nHost bridge call failed: no answer from {}\nretried the reading by hand and wrote the moisture down", TEXTS[2], silent.join(" "));
    let texts: Vec<&str> = [TEXTS[0], TEXTS[1], TEXTS[2], MORE[0], MORE[1], failed.as_str(), MORE[2], MORE[3], MORE[4], TEXTS[4]].into_iter().collect();
    let turns = log(&mut vault, &texts, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    let named: Vec<_> = named_by_the_open_ask(&mut vault).into_iter().map(|(key, _, _)| key).filter(|key| turns.contains(key)).collect();
    let mut expected = turns[..8].to_vec();
    expected.sort();
    assert_eq!(named, expected, "every turn of the span read is named, the turns past the cut too, and none of the hot tail");
}

/// The rest of a cut span (third reading, LOW owed_fold.rs 139 and 306): after a cut lands and no ask waits, the part
/// of the asked span past the cut is owed as the next fold under the same ask, as old `compaction_host/pending.rs`
/// left it for the next pass; it does not wait for another `fold.compact`.
#[test]
fn after_a_cut_lands_the_rest_of_the_asked_span_is_folded_next_with_no_second_ask() {
    let (mut vault, heard) = vault_with_a_writer_heard(Replies::Summary);
    let silent: Vec<String> = (1..=60).map(|probe| format!("probe{probe}")).collect();
    let failed = format!("{}\nHost bridge call failed: no answer from {}\nretried the reading by hand and wrote the moisture down", TEXTS[2], silent.join(" "));
    let texts: Vec<&str> = [TEXTS[0], TEXTS[1], TEXTS[2], MORE[0], MORE[1], failed.as_str(), MORE[2], MORE[3], MORE[4], TEXTS[4]].into_iter().collect();
    let turns = log(&mut vault, &texts, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    vault.ticks(16);
    let spans = epoch_spans(&mut vault);
    assert_eq!(spans.get(..2), Some(&[(1, 0, 4), (2, 5, 5)][..]), "the rest past the cut folded next from the one ask: {spans:?}");
    assert!(heard.lock().unwrap().iter().all(|note| note == NOTE), "every fold of the rest carries the ask's note");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::PENDING), 0, "no ask stays in flight once the span is folded or given up");
}

/// The third reading's MED (owed_fold.rs 185): a board step whose try finds no epoch (an erase took it after the
/// landing) ends the work and folds nothing. The landed span was cut before the order's `through`; the kept frame of
/// a turn past the cut, inside the uncut order, still reads: no frame is dropped on the uncut order's word.
#[test]
fn a_board_step_that_finds_no_epoch_ends_the_work_and_folds_no_frame_past_the_cut() {
    use pack_context_board::forms as board;
    let mut vault = vault_with_a_writer(Replies::Summary);
    let silent: Vec<String> = (1..=60).map(|probe| format!("probe{probe}")).collect();
    let failed = format!("{}\nHost bridge call failed: no answer from {}\nretried the reading by hand and wrote the moisture down", TEXTS[2], silent.join(" "));
    let texts: Vec<&str> = [TEXTS[0], TEXTS[1], TEXTS[2], MORE[0], MORE[1], failed.as_str(), MORE[2], MORE[3], MORE[4], TEXTS[4]].into_iter().collect();
    let turns = log(&mut vault, &texts, home());
    let _ = crate::set_up::marked(&mut vault, &crate::set_up::mark(&turns, 9, 9, None, "the newest turn", 10), home());
    let step = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("fold.real_vault_test"), &[b"step of turn six"]);
    let of_turn = board::BuildArgs { run: run(), step, turn: Some(turns[6].clone()), part: board::Part::State, message: None, budget_tokens: None, base: None, filler: Some(pack_context_folding::PACK) };
    let kept: board::Frame = vault.owner(pack_context_board::verbs::FRAME_BUILD, &of_turn, home());
    let frame = board::FrameRef { run: run(), frame: kept.frame.expect("a kept frame") };
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    // The landing's try, alone: the board step is the next try.
    for _ in 0..6 {
        if tries_of_the_work(&vault.ticks(1)) > 0 {
            break;
        }
    }
    vault.erase(&turns[1], home());
    let _ = vault.ticks_and_refusals(6);
    assert_eq!(epochs(&mut vault), 0, "the erase took the epoch of t0-t4");
    let read: board::Frame = vault.owner(pack_context_board::verbs::FRAME_READ, &frame, home());
    assert_eq!(read, kept, "the frame of t6, past the cut, is not folded on the uncut order's word");
}

/// The third reading's case (HIGH): a log whose first turn is only a short failure line folds. Its pin is measured
/// against the share of the whole span read, as the old driver held its pins to the request's budget, not against a
/// share of the first step alone.
#[test]
fn a_run_whose_first_turn_is_only_a_short_failure_line_folds() {
    let mut vault = vault_with_a_writer(Replies::Summary);
    let texts: Vec<&str> = ["Host bridge call failed: timeout"].into_iter().chain(TEXTS).chain(MORE).collect();
    let turns = log(&mut vault, &texts, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    vault.ticks(10);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 8)], "the span from the short failed turn to the hot tail folded");
    assert!(holding(&mut vault, b"Host bridge call failed: timeout").contains(&"memory.document (memory.document_edit)".to_string()), "the epoch's words keep the pin");
}

#[test]
fn the_hub_forms_this_pack_spells_again_read_the_bytes_of_the_hubs_own_crate() {
    use pack_context_folding::model_forms as ours;
    use pack_model_routing::forms as theirs;
    let asked = ours::CallAsked {
        bind: ours::Bind::Role("compaction".into()),
        messages: vec![ours::Message { role: ours::Role::System, parts: vec![ours::Part::Text { text: "fold".into(), signature: None }] }, ours::Message { role: ours::Role::User, parts: vec![ours::Part::Text { text: "{}".into(), signature: Some("sig".into()) }] }],
        tools: vec![ours::ToolSpec { name: "t".into(), description: "d".into(), input_schema: "{}".into() }],
        params: BTreeMap::from([("k".to_string(), "v".to_string())]),
        schema: None,
        deadline: Some(core_pack_api::rows::scope::Moment(7)),
        nobody_waits: true,
        voice: None,
    };
    let bytes = postcard::to_allocvec(&asked).unwrap();
    let read: theirs::CallAsked = postcard::from_bytes(&bytes).expect("the hub reads our call");
    assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes, "and writes the same bytes");
    let served = theirs::ServedBy { offer: "offer-writer".into(), model: "family/writer".into(), locality: Locality::ThirdParty, passed_over: Vec::new(), cost: None, attempt: run(), model_answered: None };
    let text = Part::Text { text: "{\"summary\": 1}".into(), signature: None };
    let reasoning = Part::Reasoning { text: "r".into(), signature: None, kind: pack_model_routing::forms::ReasoningKind::Summary, data: None };
    let answered = theirs::CallAnswered { parts: vec![text, reasoning], finish: Finish::Length, usage: None, served, partial: None };
    let head: ours::CallAnsweredHead = postcard::from_bytes(&postcard::to_allocvec(&answered).unwrap()).expect("we read the head of the hub's answer");
    assert_eq!((head.parts.len(), head.finish), (2, ours::Finish::Length));
    assert!(matches!(&head.parts[0], ours::Part::Text { text, .. } if text == "{\"summary\": 1}"));
}

