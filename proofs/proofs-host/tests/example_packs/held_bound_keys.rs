//! Need BOUND-KEYS and need MQ-N9, through the base host in a rooted vault with the packs of [`super::model_hub`]:
//! a held act's call names the rows its run will bind (`ActInput::binds`), and its ask freezes them. A fill bound to
//! a row the ask did not carry asks again, however long that row stood; a held act whose named row changed between
//! the ask and the yes runs nothing at the yes (merge-queue's case: a held inner act its caller bound to its evidence).

use super::home;
use super::model_hub::{Ask, Reply, hub, serving};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use proofs_host::{Build, LetIn, Vault};

fn vault() -> (Vault, LetIn) {
    let (filler, body) = serving::filler("server", false);
    let build = Build::default().with_pack(hub::declaration(), hub::body()).with_pack(filler.clone(), body);
    let mut vault = Vault::open(build);
    for declaration in [hub::declaration(), filler] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    (vault, bea)
}

fn ask(text: &str) -> Ask {
    Ask { verb: hub::SERVE, filler: Name::new("server"), text: text.into() }
}

fn served(vault: &mut Vault) -> u64 {
    let count = vault.rows_of::<u64>(&serving::served("server")).into_iter().sum();
    vault.reopen();
    count
}

/// Bea writes her draft, which then stands unchanged; her one-way send of it names NO row, and its body fills the
/// port bound to the draft's row. The ask did not carry that row: the fill asks again, nothing served before its
/// own yes.
#[test]
fn a_fill_bound_to_a_row_the_held_call_did_not_name_asks_again_however_long_the_row_stood() {
    let (mut vault, bea) = vault();
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask("a gannet"), home());
    let answer = vault.call_as(&bea.key, hub::SEND_DRAFT, &ask("a gannet"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the send waits for its ask: {answer:?}");
    vault.confirm_the_one_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the fill bound to a row the ask did not carry asks again");
    assert_eq!(served(&mut vault), 0, "nothing served under the first yes");
}

/// Merge-queue's case (need MQ-N9): Bea's ordinary work calls the one-way send naming the draft's row as what its run
/// binds; the send is held. Edited between the ask and the yes, the draft no longer stands as the ask froze it: the
/// yes runs nothing (the held send ends, the work waiting on it is refused), no second ask, nothing served.
#[test]
fn a_held_inner_act_whose_named_row_changed_between_the_ask_and_the_yes_runs_nothing_at_the_yes() {
    let (mut vault, bea) = vault();
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask("a gannet"), home());
    let answer = vault.call_as(&bea.key, hub::SEND_NAMED, &ask("a gannet"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the inner send is held and the work waits on it: {answer:?}");
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask("a skua"), home());
    vault.answer_the_one_open_ask();
    let words: Vec<String> = vault.ticks_and_refusals(8).1.into_iter().map(|refusal| refusal.word.to_string()).collect();
    assert_eq!(words, vec!["gate.envelope_changed".to_string()], "the work that waited is refused with the word of a changed row");
    assert!(vault.open_asks().is_empty(), "no second ask: the yes ran nothing");
    assert_eq!(served(&mut vault), 0, "nothing served on evidence that changed since the ask");
}

/// The same walk with the draft unchanged: the held inner send named the draft, its fill bound to it goes under
/// the one yes, and the request is served once.
#[test]
fn a_held_inner_act_whose_named_row_stood_until_the_yes_is_served_once_under_it() {
    let (mut vault, bea) = vault();
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask("a gannet"), home());
    let answer = vault.call_as(&bea.key, hub::SEND_NAMED, &ask("a gannet"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the inner send is held: {answer:?}");
    vault.confirm_the_one_open_ask();
    assert!(vault.open_asks().is_empty(), "one ask for one send");
    assert_eq!(served(&mut vault), 1, "served once under the yes");
}

/// A held act's own call names the draft (`ActInput::binds`): the frame as a caller writes it.
pub(super) fn naming_the_draft(text: &str) -> ActInput {
    ActInput { args: postcard::to_allocvec(&ask(text)).expect("plain data"), binds: vec![hub::draft_key()], ..ActInput::default() }
}
