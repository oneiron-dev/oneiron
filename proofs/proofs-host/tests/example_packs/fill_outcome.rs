//! Need MR-8 of the fan-out, through the base host in a rooted vault: `CoreCalls::fill_outcome` tells a body, when
//! its act runs again, the outcome of the fill that act already started, and starts nothing where it started none.
//! The hub's `hub.attempt_read` is ordinary work whose fill (the filler's one-way entry) is held for its own ask.

use super::home;
use super::model_hub::{Ask, Reply, hub, serving};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use proofs_host::{Build, LetIn, Vault};

fn vault() -> (Vault, LetIn) {
    let (filler, body) = serving::filler("server", false);
    let mut vault = Vault::open(Build::default().with_pack(hub::declaration(), hub::body()).with_pack(filler.clone(), body));
    for declaration in [hub::declaration(), filler] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    (vault, bea)
}

fn ask(text: &str) -> Ask {
    Ask { verb: hub::ATTEMPT_READ, filler: Name::new("server"), text: text.into() }
}

/// The door: the act's first run reads no fill and starts one, which is held; after the yes the act runs again and
/// reads that fill's answer by `fill_outcome` (not by a second call of the port), and one request is served.
#[test]
fn a_held_fill_is_read_by_its_outcome_when_its_act_runs_again_and_is_served_once() {
    let (mut vault, bea) = vault();
    let answer = vault.call_as(&bea.key, hub::ATTEMPT_READ, &ask("a plover"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the act waits on its held fill: {answer:?}");
    let receipts = vault.confirm_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(4);
    let replies = vault.rows_of::<Reply>(&hub::CARRIED_OUT);
    assert_eq!(replies.iter().map(|r| r.answer.as_str()).collect::<Vec<_>>(), vec!["answered: server served: a plover"], "the run again read the fill it started: {receipts:?} {refusals:?}");
    assert_eq!(vault.rows_of::<u64>(&serving::served("server")).into_iter().sum::<u64>(), 1, "one request served");
}

/// The door: an act that started no fill is told none, and the read starts none: no ask opens and nothing is served.
#[test]
fn a_fill_outcome_where_the_act_started_none_is_none_and_starts_nothing() {
    let (mut vault, bea) = vault();
    let reply: Reply = vault.done_by(Some(bea.key), hub::PEEK, &ask("a dunlin"), home());
    assert_eq!(reply.answer, "none");
    assert!(vault.open_asks().is_empty(), "no fill was started, so none is held for an ask");
    assert_eq!(vault.rows_of::<u64>(&serving::served("server")).into_iter().sum::<u64>(), 0, "nothing served");
}
