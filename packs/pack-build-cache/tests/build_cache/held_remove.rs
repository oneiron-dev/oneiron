//! A remove whose inner delete ALONE is held for a person (the core's held acts in depth, H2D; landing 61's rule
//! that a call that may be held names the rows it takes). The Owner's row lets the storer's own remove go with no
//! ask (its effect `buildcache.rows`); the core's `memory.delete_own` inside it is still asked (`memory.content`).

use super::*;
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, mode_row_id};
use core_gate::core_body::part_a::memory as memory_verbs;
use core_gate::core_body::part_b::checkin::{self as checkin_verbs, AnswerArgs, ModeChange};
use core_pack_api::base::register::Refusal;

/// A storer given store and remove, one result of its own stored (its store asked and confirmed), and the Owner's
/// row "never ask" for the pack's own effect, for that storer alone.
fn a_storer_whose_remove_alone_goes(vault: &mut Vault) -> (LetIn, StoreOutput) {
    let storer = vault.let_in("a storer", Some(project()));
    vault.give(Holder::person(storer.person), None, &[verbs::STORE, verbs::REMOVE], Reach::At(project()));
    vault.always_ask_for_reversible_work_of(storer.person);
    let (_, none) = confirmed_as(vault, &storer, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true));
    assert!(none.is_empty(), "{none:?}");
    let [result] = ids_listed(vault)[..] else { panic!("one result listed") };
    let key: KeyOutput = owner(vault, verbs::KEY, &step(b"int main;"), project());
    let (about, whom, author) = (Subject::Effect(pack_build_cache::EFFECT_ROWS), Whom::Person(storer.person), Author::PolicyHolder(vault.owner_person()));
    let row = ModeRow { id: mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode: Mode::NeverAsk, author };
    let written = vault.owner_answer(checkin_verbs::WRITE_MODE_ROW, &ModeChange::Put(row), core_vault::log::log_place());
    vault.done_or_confirmed(written, &checkin_verbs::WRITE_MODE_ROW);
    (storer, StoreOutput { key: key.key, result, outputs: 1, written: true })
}

/// The storer's remove: the act above waits on its held inner delete. Nothing of the entry is gone yet.
fn the_remove_waits(vault: &mut Vault, storer: &LetIn, stored: &StoreOutput) -> core_gate::types::HeldId {
    let answer = vault.call(Some(storer.key), verbs::REMOVE, frame(&RemoveArgs { key: stored.key, result: stored.result }, project()), project());
    let CallAnswer::Held { held, receipt } = answer else { panic!("the remove waits on its held delete: {answer:?}") };
    assert_eq!(receipt.verb, verbs::REMOVE);
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1, "one ask, the inner delete's: {asks:?}");
    assert_eq!((ids_listed(vault), result_rows(vault)), (vec![stored.result], 1), "nothing of the entry is gone before the yes");
    held
}

fn the_owner_says(vault: &mut Vault, reply: Reply) -> (Vec<Receipt>, Vec<Refusal>) {
    let asks = vault.open_asks();
    let [ask] = asks.as_slice() else { panic!("one open ask: {asks:?}") };
    let answer = AnswerArgs { ask: ask.ask, reply, proof: ProofKind::ConfirmByHand, effect: ask.effect };
    done(vault.owner_answer(checkin_verbs::ANSWER, &answer, core_vault::log::log_place()), &checkin_verbs::ANSWER);
    vault.ticks_and_refusals(8)
}

fn large_bytes_in_use(vault: &mut Vault) -> usize {
    vault.close();
    let n = vault.machine.closed_store().blobs_in_use().len();
    vault.reopen();
    n
}

/// After the yes the inner delete runs once and the remove ends `removed` once: the record, its row of ids and its large
/// bytes are gone. After a no nothing is gone and the remove ends refused with the no's word.
#[test]
fn a_remove_whose_inner_delete_alone_is_held_waits_and_takes_the_entry_once_after_a_yes_and_nothing_after_a_no() {
    let mut vault = installed();
    let (storer, stored) = a_storer_whose_remove_alone_goes(&mut vault);
    assert_eq!(large_bytes_in_use(&mut vault), 2, "the output's bytes and the log");
    // A no: nothing is gone, and the remove ends with the no's word.
    let _ = the_remove_waits(&mut vault, &storer, &stored);
    let (receipts, _) = the_owner_says(&mut vault, Reply::Deny);
    let ends: Vec<_> = receipts.iter().filter(|r| r.verb == verbs::REMOVE).map(|r| (r.end, r.word.clone())).collect();
    assert_eq!(ends, vec![(ReceiptEnd::Dropped, Some(Name::new("gate.ask_denied")))], "{receipts:?}");
    assert_eq!((ids_listed(&mut vault), result_rows(&mut vault)), (vec![stored.result], 1));
    assert_eq!(large_bytes_in_use(&mut vault), 2);
    assert!(vault.open_asks().is_empty());
    // A yes: the delete runs once, the remove ends `removed`, the entry and its large bytes are gone.
    let _ = the_remove_waits(&mut vault, &storer, &stored);
    let (receipts, refusals) = the_owner_says(&mut vault, Reply::ApproveOnce);
    assert!(refusals.is_empty(), "{refusals:?}");
    let removed: Vec<_> = receipts.iter().filter(|r| r.verb == verbs::REMOVE && r.end == ReceiptEnd::Applied).collect();
    assert_eq!(removed.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), vec![Some(words::REMOVED)]);
    assert_eq!((ids_listed(&mut vault), result_rows(&mut vault)), (Vec::new(), 0));
    assert_eq!(large_bytes_in_use(&mut vault), 0);
}

/// The inner delete names the rows it takes (landing 61): the Owner deletes the record between the ask and the yes,
/// and the yes takes nothing more: the remove is not answered `removed` for a row it did not take. A remove of the
/// next result asks again: a yes covers one held delete. (The word `gate.envelope_changed` needs the core: BCACHE-N8.)
#[test]
fn a_record_changed_between_the_ask_and_the_yes_is_not_taken_by_that_yes_and_the_remove_asks_again() {
    let mut vault = installed();
    let (storer, stored) = a_storer_whose_remove_alone_goes(&mut vault);
    let _ = the_remove_waits(&mut vault, &storer, &stored);
    let at = vault.stored_rows().into_iter().find(|(_, row)| row.kind == kinds::RESULT).map(|(at, _)| at).expect("the record");
    vault.reopen();
    let deleted = owner_answer(&mut vault, memory_verbs::DELETE, &at, project());
    vault.done_or_confirmed(deleted, &memory_verbs::DELETE);
    // NEEDS THE CORE (BCACHE-N8): the yes should run nothing and end the remove `gate.envelope_changed`. Today the
    // held delete runs on the changed rows and finds none: the remove takes nothing and says the result is not there.
    let (receipts, refusals) = the_owner_says(&mut vault, Reply::ApproveOnce);
    let ends: Vec<_> = receipts.iter().filter(|r| r.verb == verbs::REMOVE).map(|r| (r.end, r.word.clone())).collect();
    assert_eq!(ends, vec![(ReceiptEnd::Refused, Some(words::NO_SUCH_RESULT))], "{refusals:?}");
    assert!(vault.open_asks().is_empty(), "the ask is closed");
    // The next result of the storer's: its remove asks again, and that yes takes it.
    let (_, none) = confirmed_as(&mut vault, &storer, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-2", "tree-2", true));
    assert!(none.is_empty(), "{none:?}");
    let [next] = ids_listed(&mut vault)[..] else { panic!("one result listed") };
    let next = StoreOutput { result: next, ..stored };
    let _ = the_remove_waits(&mut vault, &storer, &next);
    let (receipts, refusals) = the_owner_says(&mut vault, Reply::ApproveOnce);
    assert!(refusals.is_empty(), "{refusals:?}");
    assert_eq!(receipts.iter().filter(|r| r.verb == verbs::REMOVE && r.end == ReceiptEnd::Applied).count(), 1, "{receipts:?}");
    assert_eq!((ids_listed(&mut vault), result_rows(&mut vault)), (Vec::new(), 0));
}

/// The row of ids is read by its record's readers alone (READY's line 2): a reader of another project, who may not
/// read the project's record, is shown no row of ids of it, by its key (the core's `memory.read_row`, at the
/// reader's own place) and by a lookup there; the Owner, who reads the record, is served through its row of ids.
#[test]
fn a_reader_who_may_not_read_the_record_is_shown_no_row_of_ids_of_it_by_key_or_by_a_lookup() {
    let mut vault = installed();
    let stored: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    set_reuse_to_any(&mut vault);
    let (ids_at, record_at) = {
        let rows = vault.stored_rows();
        let of = |kind: &Name| rows.iter().find(|(_, row)| &row.kind == kind).map(|(at, _)| at.clone()).expect("the row");
        (of(&kinds::RESULT_IDS), of(&kinds::RESULT))
    };
    vault.reopen();
    let id_text = hex::encode(&stored.result.to_stored());
    let reader = vault.let_in("a member of another project", Some(elsewhere()));
    vault.give(Holder::person(reader.person), None, &[memory_verbs::READ_ROW], Reach::At(elsewhere()));
    let mut readers_answer = Vec::new();
    for at in [&ids_at, &record_at] {
        // The core's read takes its place from the call, not the input.
        let by_key = ActInput { args: postcard::to_allocvec(at).expect("a row's key encodes"), ..ActInput::default() };
        let (output, _) = done(vault.call(Some(reader.key), memory_verbs::READ_ROW, by_key, elsewhere()), &memory_verbs::READ_ROW);
        assert!(!output.windows(id_text.len()).any(|w| w == id_text.as_bytes()), "the reader is shown nothing of {at:?}");
        assert!(!output.windows(at.key.len()).any(|w| w == at.key.as_slice()), "the reader is shown nothing of {at:?}");
        readers_answer.push(output);
    }
    let there: LookupOutput = decode(&done(vault.call(Some(reader.key), verbs::LOOKUP, frame(&asking(stored.key, "tree-1"), elsewhere()), elsewhere()), &verbs::LOOKUP).0);
    assert_eq!(there, LookupOutput::Missed);
    // The Owner reads the record by its key where the reader is shown nothing, and his lookup is served through the
    // row of ids. (The core's read by key gives no row of a table to anyone, the Owner too: a row of ids is reached
    // by the lookup alone.)
    let (output, _) = done(vault.owner_answer(memory_verbs::READ_ROW, &record_at, project()), &memory_verbs::READ_ROW);
    assert_ne!(output, readers_answer[1], "the Owner is shown the record the reader is not");
    assert_eq!(hit(lookup(&mut vault, stored.key, "tree-1")).result, stored.result);
}
