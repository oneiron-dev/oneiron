//! The pack in a real, rooted vault through the base host and the Gate (the set-up of `proofs-host`).
//!
//! The sentences of the gate (brief section 6) that need a line's moment are NOT here: nothing fires the host moment
//! `BudgetHit` (G54) and the Gate does not build a hook's enqueue (BUDGET-N2); `budget.left` waits on G151. NOTES.md
//! says which sentence waits on which. Here: `budget.tell` as a verb, by its one holder (the Owner), and the doors every
//! pack owes.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_budget_presets::forms::{LeftArgs, TellArgs, TellRow, Told, told_key};
use pack_budget_presets::{PACK, body, declaration, kinds, verbs, words};
use proofs_host::{Build, Vault, done, refused};

const TEST: Purpose = Purpose::new("budget.real_vault_test");
const LINE: &[u8] = b"stand-in-line-0001";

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

fn tell_at(passed: &[u8], cap: u64) -> TellArgs {
    TellArgs { line: LINE.to_vec(), period: 1, cap, passed: passed.to_vec(), payer_told: passed.contains(&95), removed: vec![], remeasured: vec![] }
}

fn marks(vault: &mut Vault) -> Vec<Vec<u8>> {
    let mut keys: Vec<Vec<u8>> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_TOLD).map(|(key, _)| key.key).collect();
    keys.sort();
    vault.reopen();
    keys
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = installed();
    let told: Told = vault.owner(verbs::TELL, &tell_at(&[50, 80], 100), home());
    assert_eq!(told, Told { marks_written: 2, marks_removed: 0 });
    assert_eq!(marks(&mut vault), [told_key(LINE, 1, 50).key, told_key(LINE, 1, 80).key]);
    // A repeat writes no mark twice; `budget.left` answers the one honest answer the core lets it give (G151).
    let again: Told = vault.owner(verbs::TELL, &tell_at(&[50, 80], 100), home());
    assert_eq!(again, Told::default());
    assert_eq!(refused(vault.owner_answer(verbs::LEFT, &LeftArgs {}, home())).word, words::LINE_NOT_READ);
}

#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let mut vault = installed();
    let _: Told = vault.owner(verbs::TELL, &tell_at(&[50, 80, 95], 100), home());
    vault.ticks(2);
    vault.reopen();
    vault.ticks(2);
    assert_eq!(marks(&mut vault).len(), 3, "no tick tells anything by itself, and nothing is lost");
    vault.reopen();
    let again: Told = vault.owner(verbs::TELL, &tell_at(&[50, 80, 95], 100), home());
    assert_eq!(again, Told::default(), "after a reopen nothing is told again");
    // A raised cap removes the marks above the present share, in one act.
    let raised = TellArgs { removed: vec![50, 80, 95], ..tell_at(&[], 200) };
    let removed: Told = vault.owner(verbs::TELL, &raised, home());
    assert_eq!(removed.marks_removed, 3);
    assert!(marks(&mut vault).is_empty());
}

#[test]
fn a_member_with_no_power_of_the_pack_reaches_neither_verb_here_nor_elsewhere() {
    let mut vault = installed();
    let _: Told = vault.owner(verbs::TELL, &tell_at(&[95], 100), home());
    // The pack gives no role a power: a member at home holds neither verb, here or in another place, and the
    // refusal is the Gate's, before the body.
    let member = vault.let_in("a member", Some(home()));
    for place in [home(), another()] {
        let left = refused(vault.call_as(&member.key, verbs::LEFT, &LeftArgs {}, place.clone()));
        assert_ne!(left.word, words::LINE_NOT_READ, "refused by the Gate, not by the body: {left:?}");
        let removing = TellArgs { removed: vec![95], ..tell_at(&[], 200) };
        refused(vault.call_as(&member.key, verbs::TELL, &removing, place));
    }
    assert_eq!(marks(&mut vault), [told_key(LINE, 1, 95).key], "the member removed nothing");
}

#[test]
fn an_erase_with_the_pack_switched_off_leaves_no_mark_of_the_line() {
    let mut vault = installed();
    let _: Told = vault.owner(verbs::TELL, &tell_at(&[50], 100), home());
    let key = told_key(LINE, 1, 50);
    let row: TellRow = vault.stored_rows().into_iter().find(|(k, _)| k == &key).and_then(|(_, row)| row.read_in_form().ok()).expect("the mark is stored");
    vault.reopen();
    assert!(!row.payer_told);
    let before = vault.tables_holding(LINE);
    assert!(before.iter().any(|t| t.starts_with(kinds::TABLE_TOLD.as_str())), "the line's bytes sit in the mark's key before the erase: {before:?}");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&key, home());
    let after = vault.tables_holding(LINE);
    assert!(after.iter().all(|t| !t.starts_with(kinds::TABLE_TOLD.as_str())), "no row of budget.told names the line after the erase: {after:?}");
    // The line's key is an id, not content: the core's own rows of the erase and of the calls keep it (its erase
    // mark, its receipts), as they keep every erased key. No row of the pack's stays.
}
