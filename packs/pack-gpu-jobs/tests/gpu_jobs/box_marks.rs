//! The mark of a held request to take a box down (`gpu.box_down`): how long it stands, and what the placing loop
//! sends while it stands and after it. The provider's entry that takes a box down asks, as a real provider's does.

use super::gate::set;
use super::money::{a_box_up_at, downs, marks_and_box_versions, the_provider_shows};
use super::rent_filler::{self, RATE};
use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_b::checkin::{self, AnswerArgs};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use pack_gpu_jobs::forms::RentState;
use pack_gpu_jobs::{keys, words};
use proofs_host::{Vault, done};

const WAIT_MS: u64 = 200_000;

/// A box whose request to take it down is held for an ask and marked: the vault, the box, and the asks that were
/// open before the request.
fn a_box_whose_down_is_held(resource: &str) -> (Vault, Id, usize) {
    let (mut vault, box_id) = a_box_up_at(rent_filler::provider_whose_down_asks(), resource);
    set(&mut vault, keys::RENT_DOWN_AGAIN_AFTER_MS, Value::Int(WAIT_MS as i64));
    let asks_before = vault.open_asks().len();
    vault.tick_after(31_000);
    assert_eq!(so_far(&mut vault, asks_before), (1, 0, 1), "the request is held: one ask, nothing went out, and the mark stands beside the box");
    (vault, box_id, asks_before)
}

/// The asks that stand for the box, the requests that reached the provider, and the marks beside the box.
fn so_far(vault: &mut Vault, asks_before: usize) -> (usize, u32, usize) {
    (vault.open_asks().len() - asks_before, downs(vault), marks_and_box_versions(vault).0)
}

fn the_owner_says_no_to_every_open_ask(vault: &mut Vault) {
    for ask in vault.open_asks() {
        let no = AnswerArgs { ask: ask.ask, reply: Reply::Deny, proof: ProofKind::ConfirmByHand, effect: ask.effect };
        done(vault.owner_answer(checkin::ANSWER, &no, core_vault::log::log_place()), &checkin::ANSWER);
    }
    vault.ticks_and_refusals(8);
}

/// ONE standing ask for a box holds on the provider's word that its last delete failed as well. The word sent a
/// request at every pass; with the provider's entry asking, each was held, and three passes left three more asks
/// and, on the Owner's yes to all, as many requests.
#[test]
fn the_word_that_a_delete_failed_sends_nothing_while_the_mark_of_a_held_down_stands_and_the_owners_yes_sends_one_request() {
    let (mut vault, box_id, asks_before) = a_box_whose_down_is_held("box-whose-held-down-waits");
    the_provider_shows(&mut vault, box_id, RentState::Refused { word: words::RENT_DELETE_FAILED });
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    assert_eq!(so_far(&mut vault, asks_before), (1, 0, 1), "three passes with the word while the mark stands: ONE ask, and nothing went out");
    let (_, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault)), (0, 1), "the Owner's yes sends ONE request");
}

/// A mark never stands for good. The Owner says no to the held request: nothing left, the box still stands at its
/// provider and bills. The mark stood until the box's row was written, which nothing did: the loop never asked
/// again. The mark's moment is read: inside the wait of the Setting nothing is sent, past it one new request.
#[test]
fn a_held_down_the_owner_said_no_to_is_asked_again_once_after_the_marks_wait_and_not_before() {
    let (mut vault, _, asks_before) = a_box_whose_down_is_held("box-whose-down-the-owner-refused");
    the_owner_says_no_to_every_open_ask(&mut vault);
    assert_eq!(so_far(&mut vault, asks_before), (0, 0, 1), "his no: no ask is left, nothing went out, and the mark still stands");
    for _ in 0..2 {
        vault.tick_after(31_000);
    }
    assert_eq!(so_far(&mut vault, asks_before), (0, 0, 1), "inside the mark's wait the loop sends nothing");
    vault.tick_after(WAIT_MS);
    assert_eq!(so_far(&mut vault, asks_before), (1, 0, 1), "past the mark's wait ONE new request is sent and held: one ask, and its mark took the place of the old one");
    vault.tick_after(31_000);
    assert_eq!(so_far(&mut vault, asks_before), (1, 0, 1), "inside the new mark's wait nothing more is sent");
    let (_, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!((vault.open_asks().len() - asks_before, downs(&mut vault)), (0, 1), "his yes to the new ask sends one request");
}

/// The held request left on the Owner's yes and did not take. Whether the provider then says nothing (it still
/// shows the box up) or says with the port's word that the delete failed, the marked request waits for the mark's
/// wait, and then ONE new request is sent.
#[test]
fn a_held_down_that_left_on_the_owners_yes_and_did_not_take_is_asked_again_once_after_the_marks_wait_with_the_providers_word_or_without() {
    for word in [false, true] {
        let (mut vault, box_id, asks_before) = a_box_whose_down_is_held(rent_filler::DELETE_DOES_NOT_TAKE);
        let (_, refused) = vault.confirm_every_open_ask();
        assert!(refused.is_empty(), "{refused:?}");
        assert_eq!(so_far(&mut vault, asks_before), (0, 1, 1), "the request left on his yes; the provider still shows the box, and the mark stands");
        let shown = if word { RentState::Refused { word: words::RENT_DELETE_FAILED } } else { RentState::Up { resource: rent_filler::DELETE_DOES_NOT_TAKE.into(), rate: RATE, machine: None } };
        the_provider_shows(&mut vault, box_id, shown);
        for _ in 0..2 {
            vault.tick_after(31_000);
        }
        assert_eq!(so_far(&mut vault, asks_before), (0, 1, 1), "inside the mark's wait nothing is sent (the provider's word: {word})");
        vault.tick_after(WAIT_MS);
        assert_eq!(so_far(&mut vault, asks_before), (1, 1, 1), "past the mark's wait ONE new request is sent and held (the provider's word: {word})");
    }
}

/// The core ends no ask by a wait of its own, so an ask the Owner never answers stands. The loop cannot tell it from
/// one he refused: past each wait of the mark it sends one new request, which is held as well. Inside a wait, none.
#[test]
fn a_held_down_the_owner_never_answers_is_asked_again_once_in_each_wait_of_the_mark_and_never_inside_one() {
    let (mut vault, _, asks_before) = a_box_whose_down_is_held("box-whose-ask-is-never-answered");
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    assert_eq!(so_far(&mut vault, asks_before), (1, 0, 1), "three passes inside the mark's wait: one ask");
    vault.tick_after(WAIT_MS);
    vault.tick_after(31_000);
    assert_eq!(so_far(&mut vault, asks_before), (2, 0, 1), "past the wait one new request was sent and held, and the pass after it sent none: one mark stands");
}
