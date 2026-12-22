//! The writer's call against the REAL hub `model` (pack `model-routing`): a stand-in filler of its port
//! `model.slot` answers as a writer does (one JSON object for the span asked), and the epoch lands from the work.

use crate::set_up::{home, log, run, vault_with};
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
pub(crate) const NOTE: &str = "keep the variety list";

/// The stand-in writer: `describe` says its one model is ready; `serve` reads the span asked in the request (the
/// user message, JSON) and answers one JSON object for it, as the writer's instructions ask. It keeps the note of
/// every request it served, in order.
struct Writer(Declaration, Replies, Heard);

/// The order of its own choosing the stand-in writer sends `fold.land` in [`Replies::CallsFoldLand`].
static FORGED: Mutex<Option<Vec<u8>>> = Mutex::new(None);
/// What `fold.land` answered that call: the refusal's word, or `done`.
static FORGED_ANSWER: Mutex<Option<String>> = Mutex::new(None);

/// The notes the stand-in writer was asked with, one per call.
pub(crate) type Heard = Arc<Mutex<Vec<String>>>;

/// How the stand-in writer replies.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Replies {
    /// A summary that passes the checks.
    Summary,
    /// A summary shorter than the checks' floor of 16 tokens, every time.
    TooShort,
    /// Too short for the first three calls (one fold's tries), then a summary that passes.
    TooShortThenSummary,
    /// Too short for the first call, then a summary that passes.
    TooShortOnce,
    /// A summary that passes; first, from inside the hub's walk (an act of ANOTHER pack inside fold's own act), it
    /// calls `fold.land` with the order in [`FORGED`] and keeps what it is answered in [`FORGED_ANSWER`].
    CallsFoldLand,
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
    d.grant_asked.powers = [describe, serve].into_iter().chain((replies == Replies::CallsFoldLand).then_some(verbs::LAND)).collect();
    d.words.error_words = vec![Name::new("writer.unreadable")];
    (d.clone(), Writer(d, replies, heard))
}

impl CompiledBody for Writer {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("writer.unreadable"), "the request does not read");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if name.as_str() == "writer.describe" {
            let here = SlotDescribed { models: vec![ModelHere { model: "writer-model".into(), ready: true, kinds: vec![CallKind::Generate] }], serve_keeps_no_answer: true };
            return Ok(Answer { output: postcard::to_allocvec(&here).unwrap(), ..Answer::default() });
        }
        let request: SlotRequest = postcard::from_bytes(&args).map_err(|_| unreadable())?;
        let asked = request.messages.last().and_then(|message| message.parts.iter().find_map(|part| if let Part::Text { text, .. } = part { Some(text.clone()) } else { None })).ok_or_else(unreadable)?;
        let asked: serde_json::Value = serde_json::from_str(&asked).map_err(|_| unreadable())?;
        // The writer hears the request's whole text: a test scans it for a marker of any row's words.
        let note = asked.to_string();
        if let Some(forged) = (self.1 == Replies::CallsFoldLand).then(|| FORGED.lock().unwrap().take()).flatten() {
            let answered = match core.call_verb(&verbs::LAND, &ActInput { args: forged, ..ActInput::default() }.encode()) {
                core_pack_api::InnerCall::Refused(refusal) => refusal.word.as_str().to_owned(),
                _ => "done".to_owned(),
            };
            *FORGED_ANSWER.lock().unwrap() = Some(answered);
        }
        let calls = {
            let mut heard = self.2.lock().unwrap();
            heard.push(note);
            heard.len()
        };
        // A writer keeps the request's pins word for word, as its instructions ask.
        let pins: Vec<&str> = asked["pins"].as_array().map(|pins| pins.iter().filter_map(serde_json::Value::as_str).collect()).unwrap_or_default();
        let summary = match self.1 {
            Replies::Summary | Replies::CallsFoldLand => [SUMMARY].into_iter().chain(pins).collect::<Vec<_>>().join("\n"),
            Replies::TooShortThenSummary if calls > 3 => SUMMARY.to_string(),
            Replies::TooShortOnce if calls > 1 => SUMMARY.to_string(),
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
pub(crate) fn vault_with_a_writer_that_asks(replies: Replies) -> (Vault, Heard) {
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

pub(crate) const TEXTS: [&str; 5] = ["read the heirloom seed catalogue page by page and listed the tomato varieties to sow this spring", "ran the soil test of the three raised beds and noted acidity, nitrogen and drainage for each", "planned which variety goes in which bed by sun hours", "water the beds", "check the seedlings"];

fn window_of(vault: &mut Vault, turns: &[core_pack_api::rows::store::RowKey]) -> Window {
    vault.owner(verbs::WINDOW, &WindowArgs { run: run(), turns: turns.to_vec(), step: 5, used_tokens: 10, window_tokens: 1000 }, home())
}

/// The tries of `fold.write` among these receipts (the pack's own; each try makes at most one writer's call).
fn tries_of_the_work(receipts: &[core_gate::types::Receipt]) -> usize {
    receipts.iter().filter(|receipt| receipt.verb == verbs::WRITE && receipt.actor.kind == HolderKind::Pack).count()
}

pub(crate) fn epochs(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == kinds::EPOCH).count();
    vault.reopen();
    rows
}

/// Turns that come after the first five, long enough that a summary of three of them fits its budget.
pub(crate) const MORE: [&str; 5] = ["sowed the first tray of heirloom tomato seeds under the grow light and labelled each cell by its variety name", "moved the seedlings of the first tray to the cold frame for an afternoon to harden them before the beds", "staked the tallest of the hardened seedlings in the first raised bed and watered them in with the rain barrel", "check the cold frame", "close the cold frame"];

/// The run's epochs as the Owner lists them: (number, from, through).
pub(crate) fn epoch_spans(vault: &mut Vault) -> Vec<(u64, u64, u64)> {
    let listed: pack_context_folding::forms::FoldList = vault.owner(verbs::LIST, &pack_context_folding::forms::ListArgs { run: run() }, home());
    listed.folds.iter().filter_map(|line| line.epoch.as_ref().map(|epoch| (epoch.number, epoch.from, epoch.through))).collect()
}

/// (the outside reading's HIGH 3; old `compaction/conversation/log/read_plan.rs` 175 to 210) Two epochs; an erase takes the EARLIER
/// one (one of its turns) while the later stands: the window names the later epoch and lists, raw, every turn of the
/// hole this reader is shown (the erased turn is in no list), then the hot tail. Before, the raw tail began after
/// the last epoch and the hole's turns were in no list.
#[test]
fn with_an_earlier_epoch_erased_and_a_later_one_standing_the_window_holds_the_holes_raw_turns_and_the_later_epoch() {
    let mut vault = vault_with_a_writer(Replies::Summary);
    let mut turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    turns.extend(log(&mut vault, &MORE, home()));
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    vault.ticks(6);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 2), (2, 3, 7)]);
    vault.erase(&turns[1], home());
    let window = window_of(&mut vault, &turns);
    let epoch = window.epoch.clone().expect("the later epoch stands");
    assert_eq!((epoch.number, epoch.from, epoch.through), (2, 3, 7), "the later epoch: {window:?}");
    assert_eq!(window.raw, vec![0, 2, 8, 9], "the hole's surviving turns t0 and t2 read raw, then the tail: {window:?}");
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
    // The rest of the span past the cut is owed next and folds without the note its erased turn sealed; the epoch
    // of t0-t4 is the one the erase took.
    assert!(epoch_spans(&mut vault).iter().all(|(_, from, _)| *from != 0), "the erase took the epoch of t0-t4: {:?}", epoch_spans(&mut vault));
    let read: board::Frame = vault.owner(pack_context_board::verbs::FRAME_READ, &frame, home());
    assert_eq!(read, kept, "the frame of t6, past the cut, is not folded on the uncut order's word");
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
