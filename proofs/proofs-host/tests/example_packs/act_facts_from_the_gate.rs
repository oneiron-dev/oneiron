//! What the Gate hands a body of its own act (the packs' needs HEALTH-RANDOM, ESIGN-LINK, RANK-N2,
//! TASKS-CALLER-PACK, CRIT-RUN-ACTOR), from a pack's seat: the example pack `usher`.

use super::library;
use super::usher::{self, ACT_FACTS, ACT_FACTS_THROUGH, ActFacts, BIND_DRAWN, KEEP_NUMBER, RUN, RUN_SEEN, START_RUN};
use core_pack_api::ActRun;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use super::home;
use core_gate::types::{CallAnswer, ReceiptEnd};
use proofs_host::{Build, Vault};

fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(library::declaration(), library::body()).with_pack(usher::declaration(), usher::body()));
    vault.install(&library::declaration());
    vault.install(&usher::declaration());
    vault
}

/// The door of `CoreCalls::act_random`: two draws of one act differ, another act draws other bytes, and an act a
/// body called draws other bytes than the act that called it.
#[test]
fn each_act_draws_random_bytes_of_its_own() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let first: ActFacts = vault.owner(ACT_FACTS, &(), home());
    let second: ActFacts = vault.owner(ACT_FACTS, &(), home());
    assert_ne!(first.drawn[0], first.drawn[1], "two draws of one act");
    assert!(second.drawn.iter().all(|drawn| !first.drawn.contains(drawn)), "another act draws other bytes");
    let (inner, outer): (ActFacts, [u8; 32]) = vault.owner(ACT_FACTS_THROUGH, &(), home());
    assert!(!inner.drawn.contains(&outer), "the act a body called draws other bytes than its caller");
}

/// The promise of `CoreCalls::act_random`: an act whose body waited on a held inner act, and runs again once the
/// Owner said yes to it, is handed the same bytes (a member's act: its one-way inner act asks the Owner). The body made the inner act's input from its first draw; run
/// again, it calls with the input it draws now and compares the inner act's answer: a draw that changed ends the
/// act refused `usher.drawn_changed`.
#[test]
fn an_act_run_again_after_its_inner_act_was_held_draws_the_same_bytes() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(Holder::person(bea.person), None, &[BIND_DRAWN, KEEP_NUMBER], Reach::At(home()));
    let answer = vault.call_as(&bea.key, BIND_DRAWN, &(), home());
    let CallAnswer::Held { receipt, .. } = answer else { panic!("a member's act waits on its one-way inner act: {answer:?}") };
    let mut ends = Vec::new();
    for _ in 0..6 {
        let (receipts, refusals) = vault.confirm_every_open_ask();
        assert!(refusals.is_empty(), "nothing the Owner confirmed is refused: {refusals:?}");
        ends.extend(receipts.into_iter().filter(|r| r.call == receipt.call).map(|r| (r.end, r.word)));
        if vault.open_asks().is_empty() {
            break;
        }
    }
    assert_eq!(ends, vec![(ReceiptEnd::Applied, None)], "the act ran again after its inner act and was applied once");
}

/// The door of `CoreCalls::act_spent_micros` through the base host, which hands its steady clock: a body reads the
/// time its run has taken, and a later read is never less.
#[test]
fn a_body_reads_the_time_its_run_has_taken() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let facts: ActFacts = vault.owner(ACT_FACTS, &(), home());
    let (first, second) = facts.spent.expect("the base host hands a steady clock: the time is measured");
    assert!(second >= first, "{first} then {second}");
}

/// The promise of `CoreCalls::act_spent_micros` (MED 14 of the reading of c-gate-16): the time is handed in whole
/// milliseconds, so a body can not time a read of a row it is not shown against a read of a row that is absent.
#[test]
fn a_body_reads_the_time_its_run_has_taken_in_whole_milliseconds() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    for _ in 0..3 {
        let facts: ActFacts = vault.owner(ACT_FACTS, &(), home());
        let (first, second) = facts.spent.expect("the base host hands a steady clock: the time is measured");
        assert_eq!((first % 1_000, second % 1_000), (0, 0), "{first} then {second}");
    }
}

/// The door of `CoreCalls::calling_pack`: an act called through the Gate's door is told no pack; the same verb
/// called by the body of `usher` is told `usher`, whoever started the chain.
#[test]
fn a_body_is_told_which_packs_body_called_it() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let direct: ActFacts = vault.owner(ACT_FACTS, &(), home());
    assert_eq!(direct.calling_pack, None, "called through the door");
    let (inner, _): (ActFacts, [u8; 32]) = vault.owner(ACT_FACTS_THROUGH, &(), home());
    assert_eq!(inner.calling_pack, Some(usher::PACK), "called by usher's body");
}

/// The door of `CoreCalls::run_of_act` (need CRIT-RUN-ACTOR): a member's act enqueues a run of `usher`'s own work;
/// the try of that run, an act of the pack's own, is told the run's kind and key and that the member started it, and
/// so is the act its body calls. An act through the Gate's door is told no run.
#[test]
fn a_run_started_by_an_act_knows_the_acts_actor() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let direct: ActFacts = vault.owner(ACT_FACTS, &(), home());
    assert_eq!(direct.run, None, "an act through the door belongs to no run");
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(Holder::person(bea.person), None, &[START_RUN], Reach::At(home()));
    let () = vault.done_by(Some(bea.key), START_RUN, &"review-7".to_string(), home());
    vault.ticks(3);
    let run = ActRun { kind: RUN, key: b"review-7".to_vec(), started_by: Some(Holder::person(bea.person)) };
    let seen = vault.rows_of::<(Option<ActRun>, Option<ActRun>)>(&RUN_SEEN);
    assert_eq!(seen, vec![(Some(run.clone()), Some(run))], "the try and the act its body called are told the run and who started it");
}

/// MED 11 of the reading of c-gate-16: `CoreCalls::calling_pack` stays the same when an act a body called waited on
/// a held inner act and runs again. A member calls `caller.call`, whose body calls `usher.bind_drawn`, whose one-way
/// inner act asks the Owner: run again after the yes, `bind_drawn` is still told that `caller`'s body called it
/// (it refuses `usher.caller_unsaid` when told a body called it and no pack).
#[test]
fn a_called_act_run_again_after_a_wait_is_told_the_same_calling_pack() {
    let (caller, caller_body) = proofs_host::calling_pack::calling(BIND_DRAWN);
    let mut vault = Vault::open(Build::default().with_pack(usher::declaration(), usher::body()).with_pack(caller.clone(), caller_body));
    vault.install(&usher::declaration());
    vault.install(&caller);
    vault.never_ask_for_reversible_work();
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(Holder::person(bea.person), None, &[proofs_host::calling_pack::CALL, BIND_DRAWN, KEEP_NUMBER], Reach::At(home()));
    vault.give(core_pack_api::decls::grant::pack_holder(&proofs_host::calling_pack::PACK), None, &[KEEP_NUMBER], Reach::Vault);
    let answer = vault.call_as(&bea.key, proofs_host::calling_pack::CALL, &(), home());
    let CallAnswer::Held { .. } = answer else { panic!("the member's act waits two deep on the one-way inner act: {answer:?}") };
    for _ in 0..6 {
        let (_, refusals) = vault.confirm_every_open_ask();
        assert!(refusals.is_empty(), "nothing the Owner confirmed is refused: {refusals:?}");
        if vault.open_asks().is_empty() {
            break;
        }
    }
    let called = vault.rows_of::<proofs_host::calling_pack::Called>(&proofs_host::calling_pack::TABLE_CALLED);
    // `caller.call` is also the pack's job: a tick may fire it once more, as the pack, and it asks nobody.
    assert!(!called.is_empty() && called.iter().all(|c| c.refused.is_none() && c.done.is_some()), "the called act ran again told the same calling pack: {called:?}");
}

/// MED 10 of the reading of c-gate-16: `CoreCalls::run_of_act` is told only to acts of the run's OWN pack. A try of
/// `usher`'s run calls `caller.call` of the pack `caller`, whose body calls `usher.act_facts`: neither the act of
/// the other pack's verb nor the acts inside it learn the run's key or who started it.
#[test]
fn a_run_is_not_told_to_an_act_of_another_packs_verb_or_the_acts_inside_it() {
    let (caller, caller_body) = proofs_host::calling_pack::calling(ACT_FACTS);
    let mut asking = usher::declaration();
    asking.grant_asked.powers.insert(proofs_host::calling_pack::CALL);
    let mut vault = Vault::open(Build::default().with_pack(asking.clone(), usher::body_of(asking.clone())).with_pack(caller.clone(), caller_body));
    vault.install(&asking);
    vault.install(&caller);
    vault.never_ask_for_reversible_work();
    let key = format!("{}review-8", usher::ACROSS);
    let () = vault.owner(START_RUN, &key, home());
    vault.ticks(3);
    let seen = vault.rows_of::<(Option<ActRun>, Option<ActRun>)>(&RUN_SEEN);
    assert_eq!(seen.len(), 1, "the try ran once: {seen:?}");
    assert_eq!(seen[0].0.as_ref().map(|run| run.key.clone()), Some(key.into_bytes()), "the try itself is told its run");
    assert_eq!(seen[0].1, None, "an act inside another pack's act is told no run");
}

/// DISP-N5's consequence (the lead's answer of 3 Dec): an offerer asks the powers of the verbs its fillers call, and
/// a power of a verb of a pack NOT in the build waits for that pack: the install through the Gate is done, the pack
/// answers, and the vault opens again with it.
#[test]
fn a_grant_that_asks_a_power_of_a_pack_not_in_the_build_is_installed_and_the_vault_opens_again() {
    let mut asking = usher::declaration();
    asking.grant_asked.powers.insert(Name::new("tools.module.run"));
    let mut vault = Vault::open(Build::default().with_pack(asking.clone(), usher::body_of(asking.clone())));
    vault.install(&asking);
    vault.never_ask_for_reversible_work();
    let before: ActFacts = vault.owner(ACT_FACTS, &(), home());
    vault.reopen();
    let after: ActFacts = vault.owner(ACT_FACTS, &(), home());
    assert_eq!((before.calling_pack, after.calling_pack), (None, None), "the pack answers before and after the vault opens again");
}
