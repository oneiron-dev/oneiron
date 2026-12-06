//! Need N4 of the continuity plan, run R5: the receipt of an act names the model that made its words. A small pack,
//! `drafter`, runs a try (a piece of its own work): the try asks the role `chat` through `model.generate` and writes
//! a note with the words. This pack names the model on the receipts of its served call; the Gate carries it to every
//! later act of the same try. Install and tick only; nothing is written by hand.

use crate::fillers::{ANSWER_WORDS, Script, chat, home, offer_of, offered, served_text, serves, vault_with_also};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::act::MadeWith;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version, WorkDecl, WorkTry};
use pack_model_routing::forms::{CallAnswered, Season, SlotAnswer};
use pack_model_routing::verbs;
use proofs_host::{Build, Vault, done};
use std::collections::BTreeMap;

const DRAFTER: Name = Name::new("drafter");
const NOTE: Name = Name::new("drafter.note");
const NOTES: Name = Name::new("drafter.notes");
const FORM: Name = Name::new("drafter.form");
/// What a person calls: order a try that writes the note of this key.
const ORDER: Name = Name::new("drafter.order");
/// The entry of the drafter's kind of work: it asks the model and writes the note.
const TURN: Name = Name::new("drafter.turn");
const NOT_ANSWERED: Name = Name::new("drafter.not_answered");

fn drafter() -> Declaration {
    let mut d = Declaration::new(DRAFTER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table)];
    d.effects = vec![EffectDecl { name: NOTES, guarded: false }];
    let entry = VerbDecl::write(TURN, FORM, FORM, STANDING_GRANT_WORK, Undo::Unstated, &[NOTES]);
    d.verbs = vec![VerbDecl::write(ORDER, FORM, FORM, REVERSIBLE_WORK, Undo::Unstated, &[NOTES]), VerbDecl { callers: Callers::CoreOnly, ..entry }];
    d.work = vec![WorkDecl::new(TURN)];
    // A try's acts run under the drafter's Grant, the hub's acts below them too: the walk binds and attempts.
    d.grant_asked.powers = [powers::WORK, TURN, verbs::GENERATE, verbs::BIND].into_iter().chain(verbs::ATTEMPTS).collect();
    d.words.error_words = vec![NOT_ANSWERED];
    d
}

struct Drafter;

impl CompiledBody for Drafter {
    fn pin(&self) -> Pin {
        drafter().pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let not_answered = |why: String| Refusal::new(NOT_ANSWERED, why);
        if name == &ORDER {
            let args = postcard::from_bytes::<ActInput>(input).map_err(|_| not_answered("no frame".into()))?.args;
            let key: Vec<u8> = postcard::from_bytes(&args).map_err(|_| not_answered("no key".into()))?;
            return Ok(Answer::default().enqueuing(TURN, &key, key.clone()));
        }
        let key = WorkTry::read(input)?.bytes;
        let asked = ActInput { args: postcard::to_allocvec(&chat()).expect("plain data"), ..ActInput::default() }.encode();
        let answered: CallAnswered = match core.call_verb(&verbs::GENERATE, &asked) {
            InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| not_answered("the answer does not read".into()))?,
            // Where reversible work asks, the model call waits for the Owner's yes, and this act waits on it.
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            other => return Err(not_answered(format!("the model was not asked to the end: {other:?}"))),
        };
        let words = pack_model_routing::schema_fit::text_of(&answered.parts);
        Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(NOTE, key), NOTE, cx.place, &words)), ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The model pack, fillers of these scripts, and the drafter, in a rooted vault; the role `chat` bound to the
/// first filler's offer. No row of the Owner's lifts an ask: another pack's call of the hub asks him.
fn vault_asking(scripts: &[(&'static str, Script)]) -> Vault {
    let offers: Vec<_> = scripts.iter().map(|(pack, script)| offered(pack, *script)).collect();
    vault_with_also(&offers, Build::default().with_pack(drafter(), Drafter), vec![drafter()])
}

/// The same vault, where the Owner's row says reversible work never asks.
fn vault_of(scripts: &[(&'static str, Script)]) -> Vault {
    let mut vault = vault_asking(scripts);
    vault.never_ask_for_reversible_work();
    vault
}

/// The try that writes the note `key`, ordered by the Owner and run by the ticks: what the receipt of its act that
/// wrote the note says made its words.
fn note_written_by_a_try(vault: &mut Vault, key: &str) -> Option<MadeWith> {
    done(vault.owner_answer(ORDER, &key.as_bytes().to_vec(), home()), &ORDER);
    let note = RowKey::new(NOTE, key.as_bytes().to_vec());
    let receipts = vault.ticks(3);
    let wrote = receipts.iter().find(|receipt| receipt.changed.contains(&note)).unwrap_or_else(|| panic!("no receipt of the ticks wrote the note {key}: {receipts:?}"));
    assert_eq!(wrote.verb, TURN, "the try's own act wrote the note");
    let words = vault.stored_rows().into_iter().find(|(key, _)| key == &note).and_then(|(_, row)| row.read::<String>());
    vault.reopen();
    assert_eq!(words.as_deref(), Some(ANSWER_WORDS), "the note holds the model's words");
    wrote.made_with.clone()
}

/// Every stored receipt, by key, as its bytes stand.
fn receipt_rows(vault: &mut Vault) -> BTreeMap<RowKey, Row> {
    let receipts = vault.stored_rows().into_iter().filter(|(_, row)| row.kind.as_str() == "gate.receipt").collect();
    vault.reopen();
    receipts
}

fn made_with(model: &str, answered: Option<&str>) -> Option<MadeWith> {
    Some(MadeWith { model: model.to_string(), answered: answered.map(str::to_string), kit: None })
}

// The plan's test, R5, first and second sentences: a try asks stand-in model A and writes a note: the note's receipt
// says A; the offer moves to B: the next try's receipt says B, and the receipt that said A keeps its bytes.
#[test]
fn a_try_that_asks_model_a_and_writes_a_note_names_a_on_the_notes_receipt_and_after_the_offer_moves_to_b_the_next_receipt_names_b_and_the_first_keeps_its_bytes() {
    let mut vault = vault_of(&[("filler-a", serves), ("filler-b", serves)]);
    assert_eq!(note_written_by_a_try(&mut vault, "first"), made_with("family/filler-a", None));
    let before = receipt_rows(&mut vault);
    let moved = Season { name: "latest".to_string(), roles: BTreeMap::from([("chat".to_string(), vec![offer_of("filler-b")])]), replaced: None };
    let _: pack_model_routing::forms::RowsChanged = vault.owner(verbs::SEASON_PUT, &moved, home());
    assert_eq!(note_written_by_a_try(&mut vault, "second"), made_with("family/filler-b", None));
    let after = receipt_rows(&mut vault);
    assert!(before.len() > 1, "the first try left receipts");
    for (key, row) in &before {
        assert_eq!(after.get(key).map(|row| &row.body), Some(&row.body), "a receipt written before the move keeps its bytes");
    }
}

// The plan's test, R5, first sentence, where reversible work ASKS (no row of the Owner's lifts it), followed past
// the Owner's yes. Before it: the try's model call is held, and the try's entry may not wait on it ("a try ends in
// one commit"): the Gate refuses the entry (`gate.work_entry_guarded`); nothing is sent, no note is written. The held
// model call's ask stands for the Owner. TODAY, after his first yes the core runs the try again and its model call
// is held again (a second ask); after his second yes the call is applied ALONE: the request is sent once, the filler
// serves, the call's receipt names the catalogue's model, and the try never runs again: no note, no refusal, no
// ask, an hour later too. The try never gets the served answer (the Gate keeps the kept call's answer). Pinned as today's: the needs MR-HELD-TRY-RESUME (the try runs
// again after its held model call is applied, and finds its answer) and MR-HELD-MADE-WITH (the held call's model
// reaches the receipts of the try's later acts).
#[test]
fn a_try_whose_model_call_waits_for_the_owners_yes_has_its_request_sent_after_his_second_yes_and_today_never_runs_again_and_writes_no_note() {
    use core_gate::types::{Receipt, ReceiptEnd};
    let mut vault = vault_asking(&[("filler-a", serves)]);
    let ordered = vault.owner_answer(ORDER, &b"held".to_vec(), home());
    vault.done_or_confirmed(ordered, &ORDER);
    let note = RowKey::new(NOTE, b"held".to_vec());
    let writes_the_note = |receipts: &[Receipt]| receipts.iter().any(|receipt| receipt.changed.contains(&note));
    let of = |receipts: &[Receipt], verb: &Name, end: ReceiptEnd| receipts.iter().filter(|receipt| &receipt.verb == verb && receipt.end == end).count();
    let (receipts, refused) = vault.ticks_and_refusals(3);
    assert!(refused.iter().any(|refusal| refusal.word.as_str() == "gate.work_entry_guarded"), "the try's entry may not wait on the held model call: {refused:?}");
    assert!(!writes_the_note(&receipts), "no note is written before the yes: {receipts:?}");
    assert!(receipts.iter().all(|receipt| receipt.made_with.is_none()), "no receipt names a model before the yes: {receipts:?}");
    let asks = vault.open_asks();
    assert!(matches!(asks.as_slice(), [ask] if ask.class == REVERSIBLE_WORK), "the held model call's ask stands for the Owner: {asks:?}");
    // His first yes: the try runs again, and its model call is held again.
    let (receipts, refused) = vault.confirm_every_open_ask();
    assert_eq!((of(&receipts, &verbs::GENERATE, ReceiptEnd::Held), of(&receipts, &verbs::GENERATE, ReceiptEnd::Applied), writes_the_note(&receipts)), (1, 0, false), "TODAY's: held again, nothing sent: {receipts:?} {refused:?}");
    assert_eq!(vault.open_asks().len(), 1, "TODAY's: a second ask");
    // His second yes: the model call alone is applied, and the request is sent once.
    let (receipts, refused) = vault.confirm_every_open_ask();
    let served: Vec<&Receipt> = receipts.iter().filter(|receipt| receipt.verb == verbs::GENERATE && receipt.end == ReceiptEnd::Applied).collect();
    assert!(matches!(served.as_slice(), [call] if call.made_with == made_with("family/filler-a", None)), "the call is served once and its receipt names the catalogue's model: {receipts:?}");
    assert_eq!(of(&receipts, &Name::new("filler-a.serve"), ReceiptEnd::Applied), 1, "the request is sent once: {receipts:?}");
    assert!(refused.is_empty() && vault.open_asks().is_empty(), "nothing refused, nothing asked: {refused:?}");
    // TODAY's: the try never runs again.
    let later = vault.tick_after(3_600_000);
    assert!(!writes_the_note(&receipts) && !writes_the_note(&later.receipts) && later.refused.is_empty(), "TODAY's: no note, an hour later too: {receipts:?} {later:?}");
    let stored = vault.stored_rows();
    vault.reopen();
    assert!(!stored.iter().any(|(key, _)| key == &note), "TODAY's: no note stands (MR-HELD-TRY-RESUME)");
}

/// A name a provider says answered: 60 characters, longer than the 50 an attempt keeps of it.
const SIXTY: &str = "stand-in/another-model-whose-name-runs-past-what-is-kept-x60";

fn says_a_long_name_answered(_: u64, _: Moment) -> SlotAnswer {
    let SlotAnswer::Served { parts, mut terminal } = served_text(ANSWER_WORDS) else { unreachable!() };
    terminal.model_answered = Some(SIXTY.to_string());
    SlotAnswer::Served { parts, terminal }
}

/// The same with a value shaped like an access key id inside the first 50 characters. Made up, and put together here
/// so that no key-shaped word stands in a file.
fn says_a_key_shaped_name_answered(_: u64, _: Moment) -> SlotAnswer {
    let SlotAnswer::Served { parts, mut terminal } = served_text(ANSWER_WORDS) else { unreachable!() };
    terminal.model_answered = Some(format!("stand-in/{}{}/m", "AKIA", "0123456789ABCDEF"));
    SlotAnswer::Served { parts, terminal }
}

// The second reading of run R5: the name a provider SAID answered is outside input that arrives after the request
// left. On a receipt, a name the Gate's secret scan refuses would refuse the act that sent and lose its answer, so
// no receipt names it (until a hit of the scan drops the name instead: the need MR-SAID-DROP): the try's receipts
// and the walk's own name the catalogue's model alone, and the call's answer (`ServedBy::model_answered`) carries
// the said name, cut to the 50 characters an attempt keeps. The plan's third sentence ("a filler says another model
// answered; the receipt's `answered` holds it") is NOT PASSED until then.
#[test]
fn a_filler_that_says_another_model_answered_is_served_its_receipts_name_the_catalogues_model_alone_and_the_calls_answer_carries_the_said_name() {
    let mut vault = vault_of(&[("filler-a", says_a_long_name_answered)]);
    assert_eq!(note_written_by_a_try(&mut vault, "said"), made_with("family/filler-a", None));
    let (output, receipt) = done(vault.owner_answer(verbs::GENERATE, &chat(), home()), &verbs::GENERATE);
    assert_eq!(receipt.made_with, made_with("family/filler-a", None), "the walk's own receipt names the catalogue's model alone");
    let answered: CallAnswered = postcard::from_bytes(&output).expect("the call's answer reads");
    let kept = &SIXTY[..pack_model_routing::forms::bounds::NAME_BYTES / 4];
    assert_eq!((answered.served.model.as_str(), answered.served.model_answered.as_deref()), ("family/filler-a", Some(kept)), "the call's answer carries the said name");
    let holds = |body: &[u8], word: &str| body.windows(word.len()).any(|window| window == word.as_bytes());
    let receipts = receipt_rows(&mut vault);
    assert!(receipts.values().any(|row| holds(&row.body, "family/filler-a")), "a stored receipt names the catalogue's model");
    assert!(!receipts.values().any(|row| holds(&row.body, kept)), "no stored receipt carries the said name");
}

// TODAY a said name that holds a key-shaped value still refuses the attempt whose request has left: the Gate scans
// the answer the act keeps (`AttemptAnswered` carries the name), refuses the act whole and keeps nothing of it. The
// pack cannot leave the name out first (no scan of its own; N7's `first_secret_pattern`). Pinned as today's: the
// need MR-SAID-DROP (a hit of the scan on the outside name drops that name instead of refusing a sent act).
#[test]
fn a_filler_that_says_a_key_shaped_name_answered_still_has_its_call_refused_whole_today_by_the_scan_of_the_kept_answer() {
    let mut vault = vault_of(&[("filler-a", says_a_key_shaped_name_answered)]);
    let CallAnswer::Refused { refusal, .. } = vault.owner_answer(verbs::GENERATE, &chat(), home()) else { panic!("the call is refused whole today") };
    assert_eq!(refusal.word.as_str(), "secret.content_holds_a_secret", "{refusal:?}");
    assert!(refusal.why.contains("the answer the act keeps"), "the scan of the kept answer refuses it, not the receipt's names: {refusal:?}");
}

// What the receipt mend of the twentieth run is for: on the UNKEPT call (`model.generate.unkept`, which walks with
// unkept attempts) the Gate scans no answer of an act nothing waits on, so a receipt that named the said name would
// be the only place a key-shaped value could refuse a call whose request has left. The call is Done, its receipt and
// every stored receipt name the catalogue's model alone, and the call's answer carries the said name. A later run
// that puts the said name back on a receipt fails here (the nineteenth run's bodies fail it).
#[test]
fn an_unkept_call_whose_filler_says_a_key_shaped_name_answered_is_done_its_receipt_names_the_catalogues_model_alone_and_its_answer_carries_the_said_name() {
    let mut vault = vault_of(&[("filler-a", says_a_key_shaped_name_answered)]);
    // The filler's report: it says of its own entry that the Gate keeps no answer of it.
    assert!(vault.tick_after(24 * 3_600_000).refused.is_empty());
    let (output, receipt) = done(vault.owner_answer(verbs::GENERATE_UNKEPT, &chat(), home()), &verbs::GENERATE_UNKEPT);
    assert_eq!(receipt.made_with, made_with("family/filler-a", None), "the receipt names the catalogue's model alone");
    let answered: CallAnswered = postcard::from_bytes(&output).expect("the call's answer reads");
    let said = format!("stand-in/{}{}/m", "AKIA", "0123456789ABCDEF");
    assert_eq!((answered.served.model.as_str(), answered.served.model_answered.as_deref()), ("family/filler-a", Some(said.as_str())), "the call's answer carries the said name");
    let holds = |body: &[u8]| body.windows(said.len()).any(|window| window == said.as_bytes());
    let receipts = receipt_rows(&mut vault);
    assert!(!receipts.is_empty() && !receipts.values().any(|row| holds(&row.body)), "no stored receipt carries the said name");
}
