//! The sentences of the gate (brief, section 6) that turn on who may settle: the install, the hold of an agent's
//! accept, Check-in's ask, who may answer it, one yes that MERGES once, and the ask and the fork across a close.
//! Every text is read and written through the Gate's text door (run J3) on a page whose kind admits the documents
//! pack's writers; the other sentences are in `text_door.rs`.

use crate::{home, page, vault};
use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_b::checkin::{self as checkin_verbs, AnswerArgs};
use core_gate::types::HeldId;
use core_gate::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::document::{DocumentId, OpId};
use pack_document_editing::forms::{AcceptArgs, AcceptHow, AnchorArgs, AnchorSeen, AnchoredEdit, DocumentSeen, EditArgs, Edited, ForkArgs, ForkRef, ForkState, Forked, Placement, ReadArgs, WriteWholeArgs};
use pack_document_editing::{declaration, verbs};
use proofs_host::{LetIn, Vault, refused};

const TEXT: &str = "the heron stood in the shallows at dawn";

/// A line that names a fork of the page which no act opened.
fn a_fork_nobody_opened(head: DocumentId) -> DocumentId {
    DocumentId { entity: head.entity, fork: Some(OpId(head.entity.id())) }
}

/// A text read through the Gate by the Owner.
fn text_of(vault: &mut Vault, document: DocumentId) -> String {
    match vault.owner(verbs::READ, &ReadArgs::Text { document, at: None }, home()) {
        DocumentSeen::Text(seen) => seen.text,
        other => panic!("a text read answers a text: {other:?}"),
    }
}

/// The Owner opens a fork of the head and edits it: "dawn" becomes "dusk" on the fork only.
fn an_open_fork(vault: &mut Vault, head: DocumentId) -> DocumentId {
    let forked: Forked = vault.owner(verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: Some("a calmer ending".into()) }, home());
    let AnchorSeen::Made(anchor) = vault.owner(verbs::ANCHOR, &AnchorArgs::Make { document: forked.fork, at: None, start: 35, end: 39 }, home()) else { panic!("an anchor") };
    let edit = EditArgs { document: forked.fork, edits: vec![AnchoredEdit { placement: Placement::ReplaceQuotedSpan, anchor, text: "dusk".into() }], sources: Vec::new() };
    let _: Edited = vault.owner(verbs::EDIT, &edit, home());
    forked.fork
}

/// An agent let in as a member, given `documents.accept` at the home place by the Owner's own Grant, calls it on
/// `fork`: the held act.
fn an_agents_accept_is_held(vault: &mut Vault, fork: DocumentId) -> (LetIn, HeldId) {
    let agent = vault.let_in_agent("an agent of the studio", Some(home()));
    let accept = AcceptArgs::Fork { fork, how: AcceptHow::Merge };
    // A member's role does not hold the power: a missing power is a missing verb, and nothing is asked.
    let refusal = refused(vault.call_as(&agent.key, verbs::ACCEPT, &accept, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power");
    assert!(vault.open_asks().is_empty(), "a refused call opens no ask");
    vault.give(Holder::person(agent.person), None, &[verbs::ACCEPT], Reach::At(home()));
    let answer = vault.call_as(&agent.key, verbs::ACCEPT, &accept, home());
    let CallAnswer::Held { held, receipt } = answer else { panic!("an agent's accept waits for a person's yes: {answer:?}") };
    assert_eq!((&receipt.verb, receipt.end), (&verbs::ACCEPT, ReceiptEnd::Held));
    (agent, held)
}

/// What ran in the ticks after an answer: of each receipt of `verb` that did not end held, its end and its word.
fn ran(vault: &mut Vault, verb: &Name) -> Vec<(ReceiptEnd, Option<String>)> {
    let (receipts, _) = vault.ticks_and_refusals(8);
    receipts.iter().filter(|r| &r.verb == verb && r.end != ReceiptEnd::Held).map(|r| (r.end, r.word.as_ref().map(|w| w.as_str().to_string()))).collect()
}

/// The accept ran once and merged: the head holds the fork's edit, the fork is merged, one head move stands.
fn the_accept_merged_once(vault: &mut Vault, head: DocumentId, fork: DocumentId) {
    assert_eq!(ran(vault, &verbs::ACCEPT), vec![(ReceiptEnd::Applied, Some("documents.merged".to_string()))], "one yes merges once");
    assert_eq!(text_of(vault, head), "the heron stood in the shallows at dusk", "the head holds the fork's edit");
    let DocumentSeen::Tree { forks, head_moves, .. } = vault.owner(verbs::READ, &ReadArgs::Tree { entity: head.entity, archived: true }, home()) else { panic!("a tree") };
    assert_eq!((forks.iter().find(|f| f.fork == fork).map(|f| f.state), head_moves.len()), (Some(ForkState::Merged), 1), "merged, one head move");
}

/// The four every pack owes, the first: installed by the core's verb and one tick, no step by hand; the body
/// answers through the Gate with its own words, a member holds what the preset gives and not the power to settle
/// nor to write a whole text.
#[test]
fn installed_with_no_step_by_hand_the_body_answers_through_the_gate_and_a_member_holds_no_power_to_settle() {
    assert!(declaration().requests.shapes.is_empty() && declaration().ports_offered.is_empty(), "no request leaves the vault");
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let member = vault.let_in("a member", Some(home()));
    // The Owner holds every power: his accept reaches the body, which reads the head as no fork.
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &AcceptArgs::Fork { fork: head, how: AcceptHow::Merge }, home())).word.as_str(), "documents.not_a_fork");
    // A member holds `documents.withdraw` by the preset: the call reaches the body, which finds no such fork.
    let fork = ForkRef { fork: a_fork_nobody_opened(head) };
    assert_eq!(refused(vault.call_as(&member.key, verbs::WITHDRAW, &fork, home())).word.as_str(), "documents.not_shown");
    // The same member in the same place without the power: accept, reject, reopen and undo are not theirs.
    for verb in [verbs::REJECT, verbs::REOPEN] {
        assert_eq!(refused(vault.call_as(&member.key, verb, &fork, home())).word.as_str(), "grant.missing_power");
    }
    assert_eq!(refused(vault.call_as(&member.key, verbs::ACCEPT, &AcceptArgs::Fork { fork: fork.fork, how: AcceptHow::Merge }, home())).word.as_str(), "grant.missing_power");
    // A whole new text of the head is not a member's by the preset (the brief's list): the Owner holds it.
    let whole = WriteWholeArgs { entity: head.entity, base: None, text: "the egret".into(), proposal: None, reason: None, sources: Vec::new() };
    assert_eq!(refused(vault.call_as(&member.key, verbs::WRITE_WHOLE, &whole, home())).word.as_str(), "grant.missing_power");
    // The Owner's reaches the body, which reads the text through the Gate (the text door, run J3) and writes it: the
    // page's kind admits the documents pack's writers. (On a kind that admits none the door refuses:
    // `text_door::on_a_page_whose_kind_admits_no_documents_writer_the_door_refuses_every_write_and_the_text_still_reads`.)
    let (_, receipt) = proofs_host::done(vault.owner_answer(verbs::WRITE_WHOLE, &whole, home()), &verbs::WRITE_WHOLE);
    assert_eq!(receipt.word.as_ref().map(|w| w.as_str()), Some("documents.edited"), "the Owner's whole text lands on the head");
    assert!(vault.open_asks().is_empty(), "no refused call opened an ask");
}

/// Sentence 4: an agent's `documents.accept` is held and Check-in asks; an answer from the opener's own run tree is
/// refused (`checkin.own_ask`); one yes from the Owner MERGES the fork once; a second yes changes nothing. (The
/// sentence's first words, "an agent with NO `documents.accept`", are NOT PASSED: with no power the call is refused,
/// not held (DOC-POLICY).)
#[test]
fn an_agents_accept_is_held_and_check_in_asks_the_agents_own_answer_is_refused_and_one_yes_merges_once() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let fork = an_open_fork(&mut vault, head);
    let (agent, held) = an_agents_accept_is_held(&mut vault, fork);
    let asks = vault.open_asks();
    let [ask] = asks.as_slice() else { panic!("Check-in asks once: {asks:?}") };
    assert_eq!(ask.asker, agent.person, "the ask is the agent's");

    // The opener answers its own ask. As a member it holds no power to answer an ask at all.
    let own_yes = AnswerArgs { ask: ask.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: ask.effect };
    assert_eq!(refused(vault.call_as(&agent.key, checkin_verbs::ANSWER, &own_yes, core_vault::log::log_place())).word.as_str(), "grant.missing_power");
    // Also when the Owner gives it that power, and even confirms the agent's answer himself (an agent's write
    // waits for a person): the answer is refused as the opener's own, and the accept's ask still waits.
    vault.give(Holder::person(agent.person), None, &[checkin_verbs::ANSWER], Reach::At(core_vault::log::log_place()));
    let own = vault.call_as(&agent.key, checkin_verbs::ANSWER, &own_yes, core_vault::log::log_place());
    let CallAnswer::Held { held: own_held, .. } = own else { panic!("an agent's answer waits for a person: {own:?}") };
    vault.answer_the_ask_of(own_held);
    let (receipts, _) = vault.ticks_and_refusals(8);
    let ends = |verb: &Name| receipts.iter().filter(|r| &r.verb == verb && r.end != ReceiptEnd::Held).map(|r| (r.end, r.word.as_ref().map(|w| w.as_str().to_string()))).collect::<Vec<_>>();
    assert_eq!(ends(&checkin_verbs::ANSWER), vec![(ReceiptEnd::Refused, Some("checkin.own_ask".to_string()))], "an answer from the opener's own run tree is refused");
    assert!(ends(&verbs::ACCEPT).is_empty(), "nothing ran on the opener's own word");
    assert_eq!(vault.open_asks().iter().map(|a| a.ask).collect::<Vec<_>>(), vec![ask.ask], "the accept's ask still waits for a holder");

    // One yes from the Owner: the held accept merges once.
    vault.answer_the_ask_of(held);
    the_accept_merged_once(&mut vault, head, fork);
    assert!(vault.open_asks().is_empty(), "the ask is settled");
    // A second yes is SENT, twice over. The same yes again is a new call (the host gives each call its own id):
    // Check-in's rule for the same answer to a settled ask (CK-10) returns the first settlement and writes nothing.
    // Another yes to the same ask (a go that would also stop the asking) is refused as settled. After each, no
    // accept ran again.
    let yes = |reply| AnswerArgs { ask: ask.ask, reply, proof: ProofKind::ConfirmByHand, effect: ask.effect };
    let repeated = vault.owner_answer(checkin_verbs::ANSWER, &yes(Reply::ApproveOnce), core_vault::log::log_place());
    assert!(matches!(&repeated, CallAnswer::Done { receipt, .. } if receipt.verb == checkin_verbs::ANSWER), "the same yes again is the first call's kept answer: {repeated:?}");
    assert!(ran(&mut vault, &verbs::ACCEPT).is_empty(), "the accept does not run a second time");
    assert_eq!(refused(vault.owner_answer(checkin_verbs::ANSWER, &yes(Reply::StopAsking), core_vault::log::log_place())).word.as_str(), "checkin.already_settled");
    assert!(ran(&mut vault, &verbs::ACCEPT).is_empty(), "nor on another yes");
    assert!(vault.open_asks().is_empty(), "and no second yes opened an ask");
    assert_eq!(text_of(&mut vault, head), "the heron stood in the shallows at dusk", "the head is as the one merge left it");
}

/// Sentence 5, and the second of the four every pack owes: close the vault while a fork is open and its accept is
/// pending; after a reopen and a tick the fork, its text and the ask are there, and the yes merges once.
#[test]
fn close_the_vault_while_an_accept_is_pending_after_a_reopen_and_a_tick_the_fork_its_text_and_the_ask_are_there_and_the_yes_merges_once() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let fork = an_open_fork(&mut vault, head);
    let (_, held) = an_agents_accept_is_held(&mut vault, fork);
    let before = vault.open_asks();
    vault.close();
    vault.reopen();
    assert!(ran(&mut vault, &verbs::ACCEPT).is_empty(), "a reopen and its ticks run no accept by themselves");
    assert_eq!(vault.open_asks(), before, "the ask is there after the reopen, the same one");
    let DocumentSeen::Tree { forks, .. } = vault.owner(verbs::READ, &ReadArgs::Tree { entity: head.entity, archived: false }, home()) else { panic!("a tree") };
    assert_eq!(forks.iter().find(|f| f.fork == fork).map(|f| f.state), Some(ForkState::Open), "the fork is there, open");
    assert_eq!(text_of(&mut vault, fork), "the heron stood in the shallows at dusk", "and its text");
    vault.answer_the_ask_of(held);
    the_accept_merged_once(&mut vault, head, fork);
    vault.close();
    vault.reopen();
    assert!(ran(&mut vault, &verbs::ACCEPT).is_empty() && vault.open_asks().is_empty(), "and not again after another reopen");
}
