//! Need N4 of the continuity plan, run R5: the receipt of an act names the model that made its words. A small pack,
//! `drafter`, runs a try (a piece of its own work): the try asks the role `chat` through `model.generate` and writes
//! a note with the words. This pack names the model on the receipts of its served call; the Gate carries it to every
//! later act of the same try. Install and tick only; nothing is written by hand.

use crate::fillers::{ANSWER_WORDS, Script, chat, home, offered, served_text, vault_with_also};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::act::MadeWith;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version, WorkDecl, WorkTry};
use pack_model_routing::forms::{CallAnswered, SlotAnswer};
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

/// Every stored receipt, by key, as its bytes stand.
fn receipt_rows(vault: &mut Vault) -> BTreeMap<RowKey, Row> {
    let receipts = vault.stored_rows().into_iter().filter(|(_, row)| row.kind.as_str() == "gate.receipt").collect();
    vault.reopen();
    receipts
}

fn made_with(model: &str, answered: Option<&str>) -> Option<MadeWith> {
    Some(MadeWith { model: model.to_string(), answered: answered.map(str::to_string), kit: None })
}

/// The same with a value shaped like an access key id inside the first 50 characters. Made up, and put together here
/// so that no key-shaped word stands in a file.
fn says_a_key_shaped_name_answered(_: u64, _: Moment) -> SlotAnswer {
    let SlotAnswer::Served { parts, mut terminal } = served_text(ANSWER_WORDS) else { unreachable!() };
    terminal.model_answered = Some(format!("stand-in/{}{}/m", "AKIA", "0123456789ABCDEF"));
    SlotAnswer::Served { parts, terminal }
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
