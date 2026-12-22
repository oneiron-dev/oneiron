//! Who calls `mail.fetch`, proved through the Gate. The pack's rule (`src/body/fetch.rs`, by the contract's
//! `cx.is_own_act_of(&PACK)`): "this act is my own job's, and only then does the fetch run with no person". The
//! pack's own job goes with no ask and copies every account its act reaches; every other actor calls by hand: a person
//! (`fetch_rules::a_call_by_hand_copies_only_the_accounts_inside_its_place`), a paired machine, and another pack
//! that holds the power `mail.fetch` and calls it. The machine and the other pack are `proofs-host`'s.
//!
//! The Gate's hold of a machine's call and of another pack's nested call is the start with no row of the Owner's
//! about the class; a row of the Owner's at the vault takes its place, and the body's by-hand branch then stands
//! alone (the third test).
//!
//! One sentence here is a FAILING SENTENCE of the core, kept as an ignored test with its reason for the builder
//! who mends it: the ask a paired machine's held call opens reaches no person.

use crate::fetch_rules::{HERONS};
use crate::harness::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::decls::grant::{Holder};
use core_secret::broker::Placement;
use pack_mail::forms::{CursorRow};
use pack_mail::{JOB_FETCH, kinds};

/// A vault with one connected account at the home world, and a second machine of it, paired the real way, that
/// the Owner gave the power `mail.fetch` at the vault: the two vaults and the machine as a holder.
fn paired_with_the_power() -> (Vault, proofs_host::Vault, Holder) {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS)]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    let mut second = vault.pair_a_second_machine();
    let machine = second.this_machine();
    vault.give(machine, None, &[JOB_FETCH], Reach::Vault);
    vault.exchange_with(&mut second);
    (vault, second, machine)
}

/// A FAILING SENTENCE of the core: the ask that a paired machine's held fetch opens is shown to the Owner on the
/// first machine once the copies rest; with his yes the fetch runs as the machine's, by hand: called at a place no
/// account is inside, it steps no account. Today the Owner's open asks on the first machine stay empty (the paired
/// machine's tick writes `checkin.notice` and nothing arrives), so nobody can answer and the test stops at its
/// first assertion; what follows it is the sentence the mail pack still owes for a machine.
#[test]
#[ignore = "GAP core-checkin, core-replica: the ask that a paired machine's held call opens is not shown to the Owner on the first machine once the copies rest, so no person can answer it"]
fn the_ask_of_a_paired_machines_held_fetch_reaches_the_owner_and_his_yes_lets_it_run_by_hand() {
    let (mut vault, mut second, machine) = paired_with_the_power();
    let asked = vault.service.seen().len();
    assert!(matches!(second.as_this_machine(JOB_FETCH, &(), elsewhere()), CallAnswer::Held { .. }), "a machine's call of the fetch is held for a person");
    second.ticks_and_refusals(3);
    vault.exchange_with(&mut second);
    assert_eq!(vault.open_asks().len(), 1, "the Owner is shown, on his own machine, the ask of the paired machine's held fetch");
    vault.answer_the_one_open_ask();
    vault.exchange_with(&mut second);
    let (receipts, refused) = second.ticks_and_refusals(8);
    assert!(refused.is_empty(), "{refused:?}");
    let fetched = receipts.iter().find(|r| r.verb == JOB_FETCH).unwrap_or_else(|| panic!("the machine's fetch ran after the Owner's yes: {receipts:?}"));
    assert_eq!((fetched.end, fetched.actor), (ReceiptEnd::Applied, machine), "its actor is the paired machine");
    assert_eq!(vault.service.seen().len(), asked, "a machine calls by hand: no account is inside the place of its call, and the service is asked nothing");
    assert!(second.rows_of::<CursorRow>(&kinds::TABLE_CURSOR).is_empty(), "and no account is stepped");
}
