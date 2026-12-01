//! The pack in a real, rooted vault through the base host and the Gate (the set-up of `proofs-host`).
//!
//! The sentences of the gate (brief section 6) are NOT here: each waits on a need of the core (G54: nothing fires the
//! host moment `BudgetHit`, so no level is ever reached in a vault; G151: no read of a line; G84: no notice that is no
//! ask). NOTES.md says which sentence waits on which. What is here are the doors every pack owes, as far as the core
//! lets this pack go: installed with no step by hand, close and reopen, the reader who must not.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_budget_presets::forms::{LeftArgs, TellArgs};
use pack_budget_presets::{body, declaration, kinds, verbs, words};
use proofs_host::{Build, Vault, refused};

const TEST: Purpose = Purpose::new("budget.real_vault_test");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

fn another() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn a_tell() -> TellArgs {
    TellArgs { line: b"stand-in-line-0001".to_vec(), period: 1, cap: 100, passed: vec![95], payer_told: true, removed: vec![], remeasured: vec![] }
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = installed();
    // `budget.left` answers, at the Owner's own call, the one honest answer the core lets it give today (G151).
    assert_eq!(refused(vault.owner_answer(verbs::LEFT, &LeftArgs {}, home())).word, words::LINE_NOT_READ);
    // `budget.tell` by hand, even the Owner's, writes no mark: a level is told by the line's own moment.
    assert_eq!(refused(vault.owner_answer(verbs::TELL, &a_tell(), home())).word, words::TELL_IS_THE_HOOKS);
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != kinds::TABLE_TOLD));
}

#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let mut vault = installed();
    vault.ticks(2);
    vault.reopen();
    vault.ticks(2);
    assert_eq!(refused(vault.owner_answer(verbs::LEFT, &LeftArgs {}, home())).word, words::LINE_NOT_READ);
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != kinds::TABLE_TOLD), "no tick tells anything by itself");
}

#[test]
fn a_member_with_no_power_of_the_pack_reaches_neither_verb_here_nor_elsewhere() {
    let mut vault = installed();
    // The pack gives no role a power: a member at home holds neither verb, and a tell is refused before the body.
    let member = vault.let_in("a member", Some(home()));
    for place in [home(), another()] {
        let left = refused(vault.call_as(&member.key, verbs::LEFT, &LeftArgs {}, place.clone()));
        assert_ne!(left.word, words::LINE_NOT_READ, "refused by the Gate, not by the body: {left:?}");
        let tell = refused(vault.call_as(&member.key, verbs::TELL, &a_tell(), place));
        assert_ne!(tell.word, words::TELL_IS_THE_HOOKS, "refused by the Gate, not by the body: {tell:?}");
    }
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != kinds::TABLE_TOLD));
}
