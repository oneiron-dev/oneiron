//! Need N4 of the continuity plan, run R5: the receipt of an act names the model that made its words. A small pack,
//! `drafter`, runs a try (a piece of its own work): the try asks the role `chat` through `model.generate` and writes
//! a note with the words. This pack names the model on the receipts of its served call; the Gate carries it to every
//! later act of the same try. Install and tick only; nothing is written by hand.

use crate::fillers::{ANSWER_WORDS, Script, chat, home, offer_of, offered, served_text, serves, vault_with_also};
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
/// first filler's offer.
fn vault_of(scripts: &[(&'static str, Script)]) -> Vault {
    let offers: Vec<_> = scripts.iter().map(|(pack, script)| offered(pack, *script)).collect();
    let mut vault = vault_with_also(&offers, Build::default().with_pack(drafter(), Drafter), vec![drafter()]);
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

fn says_another_model_answered(_: u64, _: Moment) -> SlotAnswer {
    let SlotAnswer::Served { parts, mut terminal } = served_text(ANSWER_WORDS) else { unreachable!() };
    terminal.model_answered = Some("stand-in/other@2".to_string());
    SlotAnswer::Served { parts, terminal }
}

fn says_its_own_name_for_the_model_asked(_: u64, _: Moment) -> SlotAnswer {
    let SlotAnswer::Served { parts, mut terminal } = served_text(ANSWER_WORDS) else { unreachable!() };
    terminal.model_answered = Some(crate::fillers::model_of("filler-a"));
    SlotAnswer::Served { parts, terminal }
}

// The plan's test, R5, third sentence: the silent switch of 1 Dec as a row. A filler whose provider says ANOTHER
// model answered: the receipt's `answered` holds it beside the model asked. Its own name for the model it was
// asked for (the offer's wire model) is no switch: `answered` is empty.
#[test]
fn a_filler_that_says_another_model_answered_puts_that_model_in_the_receipts_answered_and_its_own_name_for_the_model_asked_puts_none() {
    let mut vault = vault_of(&[("filler-a", says_another_model_answered)]);
    assert_eq!(note_written_by_a_try(&mut vault, "switched"), made_with("family/filler-a", Some("stand-in/other@2")));
    let mut vault = vault_of(&[("filler-a", says_its_own_name_for_the_model_asked)]);
    assert_eq!(note_written_by_a_try(&mut vault, "same"), made_with("family/filler-a", None));
}
