//! Who calls `mail.fetch`, proved through the Gate. The pack's rule (`src/body/fetch.rs`, `own_act`): "this act is
//! my own job's, and only then does the fetch run with no person". The pack's own job goes with no ask and copies
//! every account its act reaches; every other actor calls by hand: a person
//! (`fetch_rules::a_call_by_hand_copies_only_the_accounts_inside_its_place`), a paired machine, and another pack
//! that holds the power `mail.fetch` and calls it. The machine and the other pack are `proofs-host`'s.

use crate::fetch_rules::{HERONS, requests_of};
use crate::harness::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::decls::grant::HolderKind;
use core_secret::broker::Placement;
use pack_mail::forms::CursorRow;
use pack_mail::{JOB_FETCH, kinds};
use proofs_host::calling_pack::{self, Called, calling};

/// The door of `mail.fetch` for a machine: a second machine of the vault, paired the real way and given the power
/// `mail.fetch` by the Owner, calls it through its own host. The Gate proves the machine, finds its power and
/// HOLDS the act for a person, at a place no account is inside and at the account's own place alike: a machine's
/// fetch does not run with no person. While it waits no account is stepped: the service is asked nothing and the
/// machine's copy holds no cursor. The pack's own job, fired at a tick on the first machine, still fetches.
#[test]
fn a_paired_machine_that_calls_the_fetch_is_held_for_a_person_and_steps_no_account() {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS)]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    let mut second = vault.pair_a_second_machine();
    let machine = second.this_machine();
    vault.give(machine, None, &[JOB_FETCH], Reach::Vault);
    vault.exchange_with(&mut second);

    let asked = vault.service.seen().len();
    for place in [elsewhere(), home()] {
        let CallAnswer::Held { receipt, .. } = second.as_this_machine(JOB_FETCH, &(), place) else { panic!("a machine's call of the fetch is held for a person") };
        assert_eq!((receipt.actor, receipt.end), (machine, ReceiptEnd::Held), "the act is the paired machine's");
        assert!(!receipt.under.is_empty(), "it is held under the Grant the Owner gave the machine, not refused for a missing power");
    }
    let (receipts, refused) = second.ticks_and_refusals(4);
    assert!(refused.is_empty() && !receipts.iter().any(|r| r.verb == JOB_FETCH), "no tick runs the held fetch by itself: {receipts:?} {refused:?}");
    assert_eq!(vault.service.seen().len(), asked, "the account's login asked the service nothing");
    assert!(second.rows_of::<CursorRow>(&kinds::TABLE_CURSOR).is_empty(), "the machine's copy stepped no account");

    assert!(vault.find("herons").is_empty(), "nothing is copied yet");
    vault.fetch();
    assert_eq!(vault.find("herons").len(), 1, "the pack's own job, fired at a tick, still fetches");
}

/// The door of `own_act` for another pack: a second pack that holds the power `mail.fetch` calls it from its own
/// job, through a nested call. The fetch's actor is then that pack, not mail, so the fetch does not run with no
/// person: the Gate holds it for the Owner. With his yes it runs as a call by hand: at the vault's own place,
/// where a job runs, no account is inside, so no account is stepped, the service is asked nothing and no cursor is
/// written. The pack's own job, fired at a tick, then fetches the same account with no ask.
#[test]
fn another_pack_that_calls_the_fetch_from_its_job_is_held_and_then_answered_as_a_caller_by_hand() {
    let (caller, body) = calling(JOB_FETCH);
    let mut vault = Vault::open_beside(Mailbox::with(&[("m1", "INBOX", HERONS)]), Build::default().with_pack(caller.clone(), body));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    let asked = requests_of(&vault, "/profile");
    // The other pack's job is armed at its install and fires at that tick, as the pack.
    let mut receipts = vault.vault_mut().install(&caller).receipts;
    receipts.extend(vault.ticks(4));
    let fired = receipts.iter().find(|r| r.verb == calling_pack::CALL && r.actor.kind == HolderKind::Pack).unwrap_or_else(|| panic!("the other pack's job fired as that pack: {receipts:?}"));
    assert_eq!(fired.end, ReceiptEnd::Held, "the other pack's job waits on the fetch it called, which is held for a person");
    assert!(!receipts.iter().any(|r| r.verb == JOB_FETCH && r.end == ReceiptEnd::Applied), "no fetch ran with no person: {receipts:?}");
    assert_eq!(requests_of(&vault, "/profile"), asked, "the service is asked nothing while the fetch waits");

    // The Owner's yes. The job's try may outlive its lease while it waits: Run then refuses the old try with its
    // own word and the work is taken again; nothing else may be refused.
    vault.answer_the_one_open_ask();
    let (receipts, refused) = vault.ticks_and_refusals(8);
    assert!(refused.iter().all(|refusal| refusal.word.as_str() == "run.lease_over"), "{refused:?}");
    let fetched = receipts.iter().find(|r| r.verb == JOB_FETCH).unwrap_or_else(|| panic!("the fetch the other pack called ran after the Owner's yes: {receipts:?}"));
    assert_eq!((fetched.end, fetched.actor, fetched.outer.is_some()), (ReceiptEnd::Applied, fired.actor, true), "its actor is the other pack, the first holder of the nested call");
    let called: Vec<Called> = vault.rows_of(&calling_pack::TABLE_CALLED);
    assert!(matches!(called.as_slice(), [Called { done: Some(_), refused: None, .. }]), "the other pack was answered: its call is done: {called:?}");
    assert!(vault.rows_of::<CursorRow>(&kinds::TABLE_CURSOR).is_empty(), "another pack calls by hand: no account is inside the place of its job, and none is stepped");
    assert_eq!(requests_of(&vault, "/profile"), asked, "the account's login asked the service nothing");

    // The other pack is switched off, so that the only fetch of the next ticks is mail's own job.
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &calling_pack::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    let receipts = vault.fetch();
    assert!(receipts.iter().any(|r| r.verb == JOB_FETCH && r.end == ReceiptEnd::Applied && r.outer.is_none() && r.actor != fired.actor), "mail's own job fired with no ask: {receipts:?}");
    assert_eq!(vault.find("herons").len(), 1, "the pack's own job, fired at a tick, still fetches");
    assert_eq!(vault.rows_of::<CursorRow>(&kinds::TABLE_CURSOR).len(), 1, "and it stepped the account the other pack's call did not reach");
}
