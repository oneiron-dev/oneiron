//! A move of a pointer that is HELD FOR A PERSON, through the base host with a real ask. The Owner's row
//! "reversible work never asks" stands, and beside it his row "a pointer's move always asks": the queue's nested
//! `code.pointer.advance` is then the one act of a step that waits for him. Each guarded move is a piece of the
//! queue's own work with a key of its own: its next try finds the held act and the Owner's answer.

use crate::check_filler::{self, Checker, MARK_SLOW_RED};
use crate::code_stand_in::{self, CodeStandIn, POINTER_MOVES, PointerRow, commit_id};
use crate::{base, change, id, owner, owner_answer, pointer, repository, status};
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, mode_row_id};
use core_gate::core_body::part_b::checkin::{self, AnswerArgs, ModeChange};
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use pack_merge_queue::forms::{BatchState, Moved, ProposalState, RecheckArgs, Rechecked};
use pack_merge_queue::{body, declaration, keys, verbs};
use proofs_host::{Build, Vault, done, refused};

/// A vault with the fast check `checker` (and the slow one when `slow`), in which a pointer's move always asks.
fn vault_that_asks_for_a_pointers_move(slow: bool) -> (Vault, Id) {
    let mut vault = Vault::open(Build::default().with_pack(code_stand_in::declaration(), CodeStandIn::new()).with_pack(check_filler::declaration(), Checker::new()).with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(declaration(), body()));
    for pack in [code_stand_in::declaration(), check_filler::declaration(), pack_tasks::declaration(), declaration()] {
        vault.install(&pack);
    }
    vault.never_ask_for_reversible_work();
    let texts = |items: &[&str]| Value::List(items.iter().map(|item| Value::Text((*item).to_owned())).collect());
    done(vault.set(None, keys::CHECKS_FAST, texts(&["checker"])), &keys::CHECKS_FAST);
    done(vault.set(None, keys::CHECKS_SLOW, texts(if slow { &["checker:slow"] } else { &[] })), &keys::CHECKS_SLOW);
    let repository = repository(&mut vault);
    let (about, whom, author) = (Subject::Effect(POINTER_MOVES), Whom::Everyone, Author::PolicyHolder(vault.owner_person()));
    let row = ModeRow { id: mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode: Mode::AlwaysAsk, author };
    let written = vault.owner_answer(checkin::WRITE_MODE_ROW, &ModeChange::Put(row), core_vault::log::log_place());
    vault.done_or_confirmed(written, &checkin::WRITE_MODE_ROW);
    (vault, repository)
}

/// `ticks` ticks, `apart_ms` apart. A try that waits on a held move is refused with the Gate's word, and taken again.
fn pass(vault: &mut Vault, ticks: usize, apart_ms: u64) {
    for _ in 0..ticks {
        vault.machine.later(apart_ms);
        let (_, refused) = vault.ticks_and_refusals(1);
        assert!(refused.iter().all(|refusal| refusal.word.as_str() == "gate.work_entry_guarded"), "{refused:?}");
    }
}

/// Ticks over the steps of the queue up to the first try of its next guarded move.
fn to_the_next_move(vault: &mut Vault) {
    pass(vault, 16, 1_500);
}

/// Three more tries of a held move's work (a try that fails is taken again after one minute, then two, then four).
fn over_three_more_tries(vault: &mut Vault) {
    pass(vault, 8, 61_000);
}

/// Past the next try of the work whose move was answered (`minutes` from its last try), and the steps after it.
fn past_the_next_try(vault: &mut Vault, minutes: usize) {
    pass(vault, minutes, 61_000);
    to_the_next_move(vault);
}

fn the_owner_says_no(vault: &mut Vault) {
    let asks = vault.open_asks();
    let [ask] = asks.as_slice() else { panic!("one open ask, the held move's: {asks:?}") };
    let no = AnswerArgs { ask: ask.ask, reply: Reply::Deny, proof: ProofKind::ConfirmByHand, effect: ask.effect };
    done(vault.owner_answer(checkin::ANSWER, &no, core_vault::log::log_place()), &checkin::ANSWER);
}

fn enter(vault: &mut Vault, repository: Id, name: &str) -> Moved {
    owner(vault, verbs::ENTER, &change(repository, name, &[], None))
}

/// THE HEAD, a yes; and each prefix is a move of its own. The move to the first prefix is asked ONCE, however many
/// tries of its work pass; on the Owner's yes the head moves and the next step is taken with no new intake. The
/// move to the SECOND prefix is then held: it is one ask, and no second one is opened for it after the first prefix
/// landed. Green's move is asked once too, and a yes turns the batch green.
#[test]
fn a_held_move_of_the_head_is_asked_once_lands_on_the_owners_yes_with_no_new_intake_and_a_held_second_prefix_opens_no_second_ask() {
    let (mut vault, repository) = vault_that_asks_for_a_pointers_move(false);
    for name in ["change one", "change two"] {
        enter(&mut vault, repository, name);
    }
    to_the_next_move(&mut vault);
    over_three_more_tries(&mut vault);
    assert_eq!((vault.open_asks().len(), pointer(&mut vault, repository, "head")), (1, PointerRow { to: base(), moves: 1 }), "one ask for the first prefix, over every try of its work; no move without the yes");
    let ready = status(&mut vault, repository);
    let changes: Vec<Id> = ready.batches[0].proposals.iter().map(|id| ready.proposals.iter().find(|row| row.proposal == *id).expect("a proposal of the batch").change).collect();
    let (first, full) = (commit_id(repository, base(), &changes[..1]), commit_id(repository, base(), &changes));

    vault.answer_the_one_open_ask();
    past_the_next_try(&mut vault, 9);
    let part = status(&mut vault, repository);
    assert_eq!((pointer(&mut vault, repository, "head"), part.batches[0].landed_through), (PointerRow { to: first, moves: 2 }, 1), "the yes moved the head to the first prefix, once, and the rows follow with no new intake");
    assert_eq!(vault.open_asks().len(), 1, "the second prefix is asked for, by the step the landed move owed");
    over_three_more_tries(&mut vault);
    assert_eq!((vault.open_asks().len(), pointer(&mut vault, repository, "head").moves), (1, 2), "a held second prefix is ONE ask after the first has landed, over every try of its work, with no move");

    vault.answer_the_one_open_ask();
    past_the_next_try(&mut vault, 9);
    assert_eq!((pointer(&mut vault, repository, "head"), pointer(&mut vault, repository, "green").moves, vault.open_asks().len()), (PointerRow { to: full, moves: 3 }, 1, 1), "the batch landed; green's move is the one ask now");
    vault.answer_the_one_open_ask();
    past_the_next_try(&mut vault, 2);
    let green = status(&mut vault, repository);
    assert_eq!((green.batches[0].state, pointer(&mut vault, repository, "green"), vault.open_asks().len()), (BatchState::Green, PointerRow { to: full, moves: 2 }, 0), "green follows on the yes, once");
    assert!(green.proposals.iter().all(|row| row.state == ProposalState::Green));
}

/// THE HEAD and GREEN, a no. The Owner's no to the head's move lands nothing: the batch is ready for a person's own
/// landing, its change waits and says why, and the queue asks no second time. In a second vault the head's move
/// is confirmed and green's is refused: green does not move, the landed change says why, nothing is asked again.
#[test]
fn the_owners_no_to_a_held_move_of_the_head_or_of_green_moves_nothing_hands_the_change_to_a_person_with_the_reason_and_asks_no_second_time() {
    let (mut vault, repository) = vault_that_asks_for_a_pointers_move(false);
    enter(&mut vault, repository, "change one");
    to_the_next_move(&mut vault);
    the_owner_says_no(&mut vault);
    past_the_next_try(&mut vault, 2);
    over_three_more_tries(&mut vault);
    let refused = status(&mut vault, repository);
    assert_eq!((pointer(&mut vault, repository, "head"), vault.open_asks().len()), (PointerRow { to: base(), moves: 1 }, 0), "the head did not move and nothing is asked a second time");
    assert_eq!((refused.batches[0].state, refused.proposals[0].state, refused.proposals[0].held_for.first().map(String::as_str)), (BatchState::Ready, ProposalState::HeldForPerson, Some("landing_refused")), "the change waits for a person and says why");

    let (mut vault, repository) = vault_that_asks_for_a_pointers_move(false);
    enter(&mut vault, repository, "change one");
    to_the_next_move(&mut vault);
    vault.answer_the_one_open_ask();
    past_the_next_try(&mut vault, 2);
    assert_eq!((pointer(&mut vault, repository, "head").moves, vault.open_asks().len()), (2, 1), "the head moved on the yes; green's move is asked");
    the_owner_says_no(&mut vault);
    past_the_next_try(&mut vault, 2);
    over_three_more_tries(&mut vault);
    let landed = status(&mut vault, repository);
    assert_eq!((pointer(&mut vault, repository, "green"), vault.open_asks().len()), (PointerRow { to: base(), moves: 1 }, 0), "green did not move and nothing is asked a second time");
    assert_eq!((landed.batches[0].state, landed.proposals[0].state, landed.proposals[0].held_for.first().map(String::as_str)), (BatchState::Landed, ProposalState::Landed, Some("green_refused")), "the landed change says that green's move was refused");
}

/// THE ROLL-BACK, a yes and a no. A slow check fails on the landed tree: the move of the head back to green is
/// asked once. On the Owner's yes the head goes back and the change is returned with the failing verdict. On his
/// no (a second vault) the head stays, the change says why, and nothing is asked a second time.
#[test]
fn a_held_roll_back_of_the_head_goes_back_to_green_on_the_owners_yes_and_on_his_no_stays_says_why_and_asks_no_second_time() {
    for yes in [true, false] {
        let (mut vault, repository) = vault_that_asks_for_a_pointers_move(true);
        let tree = commit_id(repository, base(), &[id("change one")]);
        let _: () = owner(&mut vault, MARK_SLOW_RED, &tree);
        enter(&mut vault, repository, "change one");
        to_the_next_move(&mut vault);
        vault.answer_the_one_open_ask();
        past_the_next_try(&mut vault, 2);
        assert_eq!((pointer(&mut vault, repository, "head"), vault.open_asks().len()), (PointerRow { to: tree, moves: 2 }, 1), "the change landed and its slow check failed: the roll-back is the one ask");
        if yes {
            vault.answer_the_one_open_ask();
        } else {
            the_owner_says_no(&mut vault);
        }
        past_the_next_try(&mut vault, 2);
        over_three_more_tries(&mut vault);
        let seen = status(&mut vault, repository);
        let of_the_change = (seen.batches[0].state, seen.proposals[0].state, seen.proposals[0].held_for.first().cloned());
        if yes {
            assert_eq!((pointer(&mut vault, repository, "head"), of_the_change, seen.proposals[0].returned_with.is_some()), (PointerRow { to: base(), moves: 3 }, (BatchState::RolledBack, ProposalState::Returned, None), true), "rolled back once, the change returned with the failing verdict");
        } else {
            assert_eq!((pointer(&mut vault, repository, "head"), of_the_change), (PointerRow { to: tree, moves: 2 }, (BatchState::Landed, ProposalState::Landed, Some("roll_back_refused".to_owned()))), "the head stays and the change says why");
        }
        assert_eq!((vault.open_asks().len(), pointer(&mut vault, repository, "green").moves), (0, 1), "nothing is asked a second time, and green never moved");
    }
}

/// A move that waits for a person does not land on evidence that was taken away meanwhile: while the head's move
/// is held, `queue.recheck` of the check it was judged on is refused with the word that says so, and the verdict
/// stands. After the move ended (the Owner's yes) a recheck of the slow phase's turn is the usual one again.
#[test]
fn while_a_move_of_the_head_waits_for_a_person_queue_recheck_of_its_check_is_refused_with_queue_move_waits_and_the_verdict_stands() {
    let (mut vault, repository) = vault_that_asks_for_a_pointers_move(false);
    enter(&mut vault, repository, "change one");
    to_the_next_move(&mut vault);
    let held = status(&mut vault, repository);
    assert_eq!((vault.open_asks().len(), held.batches[0].moving.is_some()), (1, true), "the head's move is held, and the batch's row names the move that is on its way");
    let fast = held.verdicts[0].verdict;
    assert_eq!(refused(owner_answer(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: fast })).word.as_str(), "queue.move_waits");
    assert!(status(&mut vault, repository).verdicts[0].stands, "nothing the move was judged on was taken away");

    vault.answer_the_one_open_ask();
    past_the_next_try(&mut vault, 2);
    let landed = status(&mut vault, repository);
    assert_eq!((pointer(&mut vault, repository, "head").moves, landed.batches[0].landed_through), (2, 1), "the yes lands the change on the evidence it was judged on");
    // The landed batch owes no fast check any more: the recheck is the usual refusal, not the move's.
    assert_eq!(refused(owner_answer(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: fast })).word.as_str(), "queue.not_ready");
    let _: Option<Rechecked> = None;
}
