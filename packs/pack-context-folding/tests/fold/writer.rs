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
/// Wire models requested from the stand-in writer, one per call.
type Models = Arc<Mutex<Vec<String>>>;

/// Optional override for the summary string returned by the stand-in writer.
type Scripted = Option<Arc<Mutex<String>>>;

struct Writer(Declaration, Name, Name, Replies, Heard, Models, Scripted);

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

fn writer(
    replies: Replies,
    heard: Heard,
    models: Models,
    scripted: Scripted,
) -> (Declaration, Writer) {
    named_writer(WRITER, replies, heard, models, scripted)
}

fn named_writer(
    pack: &str,
    replies: Replies,
    heard: Heard,
    models: Models,
    scripted: Scripted,
) -> (Declaration, Writer) {
    let name_of = |suffix: &str| Name::parse(&format!("{pack}.{suffix}")).expect("valid pack name");
    let (describe, serve, effect, unreadable) = (
        name_of("describe"),
        name_of("serve"),
        name_of("calls"),
        name_of("unreadable"),
    );
    let mut d = Declaration::new(Name::parse(pack).expect("valid pack"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
    let mut entry = VerbDecl::write(
        serve.clone(),
        form::SLOT_REQUEST,
        form::SLOT_ANSWER,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    )
    .filling(pack_model_routing::port::SLOT, pack_model_routing::port::SERVE);
    entry.answer_not_kept = true;
    let desc_verb = VerbDecl::read(describe.clone(), form::NOTHING, form::SLOT_DESCRIBED)
        .filling(pack_model_routing::port::SLOT, pack_model_routing::port::DESCRIBE);
    d.verbs = vec![desc_verb, entry];
    d.ports_filled = vec![pack_model_routing::port::SLOT];
    d.grant_asked.powers = [describe.clone(), serve]
        .into_iter()
        .chain((replies == Replies::CallsFoldLand).then_some(verbs::LAND))
        .collect();
    d.words.error_words = vec![unreadable.clone()];
    (d.clone(), Writer(d, describe, unreadable, replies, heard, models, scripted))
}

impl CompiledBody for Writer {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(self.2.clone(), "the request does not read");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if name == &self.1 {
            let here = SlotDescribed {
                models: vec![
                    ModelHere {
                        model: "writer-model".into(),
                        ready: true,
                        kinds: vec![CallKind::Generate],
                    },
                    ModelHere {
                        model: "custom-writer-model".into(),
                        ready: true,
                        kinds: vec![CallKind::Generate],
                    },
                ],
                serve_keeps_no_answer: true,
            };
            return Ok(Answer { output: postcard::to_allocvec(&here).unwrap(), ..Answer::default() });
        }
        let request: SlotRequest = postcard::from_bytes(&args).map_err(|_| unreadable())?;
        self.5.lock().unwrap().push(request.model.clone());
        let asked = request.messages.last().and_then(|message| message.parts.iter().find_map(|part| if let Part::Text { text, .. } = part { Some(text.clone()) } else { None })).ok_or_else(unreadable)?;
        let asked: serde_json::Value = serde_json::from_str(&asked).map_err(|_| unreadable())?;
        // The writer hears the request's whole text: a test scans it for a marker of any row's words.
        let note = asked.to_string();
        if let Some(forged) = (self.3 == Replies::CallsFoldLand).then(|| FORGED.lock().unwrap().take()).flatten() {
            let answered = match core.call_verb(&verbs::LAND, &ActInput { args: forged, ..ActInput::default() }.encode()) {
                core_pack_api::InnerCall::Refused(refusal) => refusal.word.as_str().to_owned(),
                _ => "done".to_owned(),
            };
            *FORGED_ANSWER.lock().unwrap() = Some(answered);
        }
        let calls = {
            let mut heard = self.4.lock().unwrap();
            heard.push(note);
            heard.len()
        };
        // A writer keeps the request's pins word for word, as its instructions ask.
        let pins: Vec<&str> = asked["pins"].as_array().map(|pins| pins.iter().filter_map(serde_json::Value::as_str).collect()).unwrap_or_default();
        let summary = if let Some(scripted) = &self.6 {
            scripted.lock().unwrap().clone()
        } else {
            match self.3 {
                Replies::Summary | Replies::CallsFoldLand => [SUMMARY]
                    .into_iter()
                    .chain(pins)
                    .collect::<Vec<_>>()
                    .join("\n"),
                Replies::TooShortThenSummary if calls > 3 => SUMMARY.to_string(),
                Replies::TooShortOnce if calls > 1 => SUMMARY.to_string(),
                Replies::DropsPins => SUMMARY.to_string(),
                _ => "beds".to_string(),
            }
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
    let (declaration, body) = writer(replies, heard.clone(), Models::default(), None);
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

/// BUG-033 & BUG-034: `fold.land` honors `fold.writer` (`"auto"` or empty -> `compaction`,
/// otherwise the configured role name) and parses all `fold.check` map keys into `CheckPolicy`
/// while preserving `CheckPolicy::default()` for any omitted keys.
#[test]
fn owed_fold_honors_fold_writer_and_fold_check_settings() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::decls::setting::Value;
    use pack_context_folding::forms::{FoldList, ListArgs};
    use pack_context_folding::keys;

    let heard = Heard::default();
    let models = Models::default();
    let scripted = Arc::new(Mutex::new(SUMMARY.to_string()));
    let (declaration, body) = writer(
        Replies::Summary,
        heard,
        models.clone(),
        Some(scripted.clone()),
    );
    let first = [pack_model_routing::declaration(), declaration.clone()];
    let mut vault = vault_with(
        |build| {
            build
                .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
                .with_pack(declaration, body)
        },
        &first,
    );
    let place = home();
    let provider = Provider {
        name: WRITER.into(),
        filler: Name::new(WRITER),
        locality: Locality::ThirdParty,
        host: Some("writer.example.com".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model {
        id: "family/writer".into(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 100_000,
        max_output_tokens: 1_000,
        prices: Prices::default(),
        descriptions: ["a model".into(), String::new(), String::new(), String::new()],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offer_default = Offer {
        name: "offer-writer".into(),
        model: model.id.clone(),
        provider: WRITER.into(),
        wire_model: "writer-model".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    let offer_custom = Offer {
        name: "offer-custom".into(),
        model: model.id.clone(),
        provider: WRITER.into(),
        wire_model: "custom-writer-model".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    let season = Season {
        name: "latest".into(),
        roles: BTreeMap::from([
            ("compaction".to_string(), vec!["offer-writer".to_string()]),
            ("summary-custom".to_string(), vec!["offer-custom".to_string()]),
        ]),
        replaced: None,
    };
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::PROVIDER_PUT, &provider, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::MODEL_PUT, &model, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &offer_default, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &offer_custom, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::SEASON_PUT, &season, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), place);
    vault.never_ask_for_reversible_work();
    vault.put_setting(keys::TRIES, Value::Int(1));

    let purpose = Purpose::new("fold.settings_test");
    let run_id = |label: &[u8]| Id::of(purpose, &[label]);
    let run_epochs = |vault: &mut Vault, id: Id| -> usize {
        let listed: FoldList = vault.owner(verbs::LIST, &ListArgs { run: id }, place);
        listed.folds.iter().filter(|line| line.epoch.is_some()).count()
    };
    let compact_and_tick =
        |vault: &mut Vault, id: Id, turns: &[core_pack_api::rows::store::RowKey]| {
        let _: CompactAsked = vault.owner(
            verbs::COMPACT,
            &CompactArgs {
                run: id,
                turns: turns.to_vec(),
                note: None,
            },
            place,
        );
        vault.ticks(6);
    };
    let check_map = |pairs: &[(&str, i64)]| -> Value {
        Value::Map(
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), Value::Int(*v)))
                .collect(),
        )
    };

    // --- BUG-033: `fold.writer` custom role, empty fallback, and `"auto"` fallback ---
    let writer_run = run_id(b"writer-role");
    let mut turns = log(&mut vault, &TEXTS, place);

    vault.put_setting(keys::WRITER, Value::Text("summary-custom".into()));
    compact_and_tick(&mut vault, writer_run, &turns);
    assert_eq!(run_epochs(&mut vault, writer_run), 1);
    assert_eq!(
        models.lock().unwrap().as_slice(),
        ["custom-writer-model"],
        "fold.writer='summary-custom' must bind the configured role"
    );

    turns.extend(log(&mut vault, &MORE, place));
    vault.put_setting(keys::WRITER, Value::Text(String::new()));
    compact_and_tick(&mut vault, writer_run, &turns);
    assert_eq!(run_epochs(&mut vault, writer_run), 2);
    assert_eq!(
        models.lock().unwrap().as_slice(),
        ["custom-writer-model", "writer-model"],
        "empty fold.writer must fall back to compaction"
    );

    turns.extend(log(&mut vault, &MORE, place));
    vault.put_setting(keys::WRITER, Value::Text("auto".into()));
    compact_and_tick(&mut vault, writer_run, &turns);
    assert_eq!(run_epochs(&mut vault, writer_run), 3);
    assert_eq!(
        models.lock().unwrap().as_slice(),
        ["custom-writer-model", "writer-model", "writer-model"],
        "fold.writer='auto' must bind compaction"
    );

    // --- BUG-034: `fold.check` floor and repeat thresholds (omitted keys keep Default) ---
    let turns = log(&mut vault, &TEXTS, place);

    // 1. `min_tokens`: 8-byte summary fails default floor (16), succeeds when lowered to 4.
    let floor_run = run_id(b"check-floor");
    *scripted.lock().unwrap() = "short ok".to_string();
    compact_and_tick(&mut vault, floor_run, &turns);
    assert_eq!(
        run_epochs(&mut vault, floor_run),
        0,
        "default min_tokens (16) rejects 8-byte summary"
    );
    vault.put_setting(keys::CHECK, check_map(&[("min_tokens", 4)]));
    compact_and_tick(&mut vault, floor_run, &turns);
    assert_eq!(
        run_epochs(&mut vault, floor_run),
        1,
        "fold.check.min_tokens=4 accepts 8-byte summary while omitted keys keep defaults"
    );

    // 2. `max_repeated_line_percent`: 50% repeated lines rejected at 25%, accepted at default 50%.
    let lines_run = run_id(b"check-repeated-lines");
    *scripted.lock().unwrap() = "line alpha\nline alpha\nline beta\nline gamma".to_string();
    vault.put_setting(keys::CHECK, check_map(&[("max_repeated_line_percent", 25)]));
    compact_and_tick(&mut vault, lines_run, &turns);
    assert_eq!(
        run_epochs(&mut vault, lines_run),
        0,
        "fold.check.max_repeated_line_percent=25 rejects 50% repeated lines"
    );
    vault.clear_setting(keys::CHECK);
    compact_and_tick(&mut vault, lines_run, &turns);
    assert_eq!(
        run_epochs(&mut vault, lines_run),
        1,
        "default max_repeated_line_percent (50) accepts 50% repeated lines"
    );

    // 3. `max_consecutive_repeats`: 3 consecutive repeats rejected at 3, accepted at 4.
    let loop_run = run_id(b"check-consecutive-loop");
    *scripted.lock().unwrap() = "echo echo echo foxtrot golf hotel india".to_string();
    vault.put_setting(keys::CHECK, check_map(&[("max_consecutive_repeats", 3)]));
    compact_and_tick(&mut vault, loop_run, &turns);
    assert_eq!(
        run_epochs(&mut vault, loop_run),
        0,
        "fold.check.max_consecutive_repeats=3 rejects 3 consecutive repeats"
    );
    vault.put_setting(keys::CHECK, check_map(&[("max_consecutive_repeats", 4)]));
    compact_and_tick(&mut vault, loop_run, &turns);
    assert_eq!(
        run_epochs(&mut vault, loop_run),
        1,
        "fold.check.max_consecutive_repeats=4 accepts 3 consecutive repeats"
    );

    // 4. `distinct_min_words` + `min_distinct_word_percent`: 10 words with 5 distinct (50%)
    // rejected at (distinct_min_words=8, min_distinct_word_percent=60),
    // accepted when distinct_min_words=12.
    let distinct_run = run_id(b"check-distinct-words");
    *scripted.lock().unwrap() = "one two three one two three one four five one".to_string();
    vault.put_setting(
        keys::CHECK,
        check_map(&[("distinct_min_words", 8), ("min_distinct_word_percent", 60)]),
    );
    compact_and_tick(&mut vault, distinct_run, &turns);
    assert_eq!(
        run_epochs(&mut vault, distinct_run),
        0,
        "fold.check distinct word screen rejects 5/10 distinct words at min 60% over >=8 words"
    );
    vault.put_setting(
        keys::CHECK,
        check_map(&[("distinct_min_words", 12), ("min_distinct_word_percent", 60)]),
    );
    compact_and_tick(&mut vault, distinct_run, &turns);
    assert_eq!(
        run_epochs(&mut vault, distinct_run),
        1,
        "fold.check.distinct_min_words=12 skips distinct screen on 10-word summary"
    );
}


/// A vault under the default policy (the writer's `model.generate.unkept` call is held for Owner approval) with both
/// an on-device filler (`local-writer`, `host: None`) and a cloud filler (`cloud-writer`, `host: Some(...)`) installed;
/// initially season `latest` binds `compaction` ONLY to `offer-local`.
pub(crate) fn vault_with_home_and_cloud_writers(replies: Replies) -> (Vault, Heard, Heard) {
    let local_heard = Heard::default();
    let cloud_heard = Heard::default();
    let (local_decl, local_body) =
        named_writer("local-writer", replies, local_heard.clone(), Models::default(), None);
    let (cloud_decl, cloud_body) =
        named_writer("cloud-writer", replies, cloud_heard.clone(), Models::default(), None);
    let first = [
        pack_model_routing::declaration(),
        local_decl.clone(),
        cloud_decl.clone(),
    ];
    let mut vault = vault_with(
        |build| {
            build
                .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
                .with_pack(local_decl, local_body)
                .with_pack(cloud_decl, cloud_body)
        },
        &first,
    );
    let place = home();
    let local_provider = Provider {
        name: "local-writer".into(),
        filler: Name::new("local-writer"),
        locality: Locality::OnDevice,
        host: None,
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let cloud_provider = Provider {
        name: "cloud-writer".into(),
        filler: Name::new("cloud-writer"),
        locality: Locality::ThirdParty,
        host: Some("cloud-writer.example.com".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model {
        id: "family/writer".into(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 100_000,
        max_output_tokens: 1_000,
        prices: Prices::default(),
        descriptions: ["a model".into(), String::new(), String::new(), String::new()],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let local_offer = Offer {
        name: "offer-local".into(),
        model: model.id.clone(),
        provider: "local-writer".into(),
        wire_model: "writer-model".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    let cloud_offer = Offer {
        name: "offer-cloud".into(),
        model: model.id.clone(),
        provider: "cloud-writer".into(),
        wire_model: "writer-model".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    let season = Season {
        name: "latest".into(),
        roles: BTreeMap::from([("compaction".to_string(), vec!["offer-local".to_string()])]),
        replaced: None,
    };
    let _: RowsChanged =
        vault.owner(pack_model_routing::verbs::PROVIDER_PUT, &local_provider, place);
    let _: RowsChanged =
        vault.owner(pack_model_routing::verbs::PROVIDER_PUT, &cloud_provider, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::MODEL_PUT, &model, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &local_offer, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &cloud_offer, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::SEASON_PUT, &season, place);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), place);
    vault.never_ask_for_reversible_work();
    vault.always_ask_for_effect(pack_model_routing::effects::WALK_BOUND);
    (vault, local_heard, cloud_heard)
}
