//! The pack in a real, rooted vault through the base host and the Gate (the set-up of `proofs-host`).
//!
//! The sentences of the gate (brief section 6) are NOT here: nothing fires the host moment `BudgetHit` (G54), so no
//! level is reached in a real vault and no mark is ever written in one. NOTES.md says which sentence waits on what.
//! Here: the install with the one power the pack asks, and the door that stands today: `budget.tell` is the entry
//! of the pack's own work, and nobody tells by hand.

use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::Place;
use pack_budget_presets::forms::{Passed, Said, TellArgs};
use pack_budget_presets::{body, declaration, kinds, verbs};
use proofs_host::{Build, Vault, refused};

const TEST: Purpose = Purpose::new("budget.real_vault_test");
/// The Gate's word for a call by hand of an entry only the core calls.
const ONLY_THE_CORE_CALLS_IT: &str = "gate.no_such_verb";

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

/// A telling as a caller by hand would wish it: `land` marked as told for a line, with nobody told.
fn a_telling_by_hand() -> TellArgs {
    let passed = vec![Passed { share: 95, agent_told: true, payer_owed: false }];
    TellArgs { line: b"stand-in-line-0001".to_vec(), period: 1, cap: 100, passed, said: Said::Land }
}

fn marks(vault: &mut Vault) -> usize {
    let marks = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_TOLD).count();
    vault.reopen();
    marks
}

#[test]
fn installed_with_no_step_by_hand_and_the_owner_tells_nothing_by_hand() {
    // The install takes the Grant the pack asks, which names `budget.tell` alone (no read of Memory).
    let mut vault = installed();
    let by_hand = refused(vault.owner_answer(verbs::TELL, &a_telling_by_hand(), home()));
    assert_eq!(by_hand.word.as_str(), ONLY_THE_CORE_CALLS_IT);
    assert!(by_hand.why.contains("budget.tell is an entry only the core calls"), "the installed entry refused, not a missing pack: {by_hand:?}");
    assert_eq!(marks(&mut vault), 0);
    // After a close and a reopen the entry stands as it stood.
    let again = refused(vault.owner_answer(verbs::TELL, &a_telling_by_hand(), home()));
    assert_eq!(again.word.as_str(), ONLY_THE_CORE_CALLS_IT);
    assert_eq!(marks(&mut vault), 0);
}

#[test]
fn a_member_and_a_holder_of_the_power_in_another_place_mark_no_level_as_told() {
    let mut vault = installed();
    let member = vault.let_in("a member", Some(home()));
    // A second person holds the very power `budget.tell`, by a Grant of the Owner's, in ANOTHER place.
    let holder = vault.let_in("a holder elsewhere", Some(another()));
    vault.give(Holder::person(holder.person), None, &[verbs::TELL], Reach::At(another()));
    for key in [&member.key, &holder.key] {
        for place in [home(), another()] {
            let refusal = refused(vault.call_as(key, verbs::TELL, &a_telling_by_hand(), place));
            assert_eq!(refusal.word.as_str(), ONLY_THE_CORE_CALLS_IT, "refused by the Gate before the body: {refusal:?}");
        }
    }
    assert_eq!(marks(&mut vault), 0, "no level of any line is marked as told by a hand");
}
