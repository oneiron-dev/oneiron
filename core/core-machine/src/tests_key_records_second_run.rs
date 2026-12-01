//! The key records after their two readings (the encryption switch, piece 6, second run): who may
//! sign an Owner-only act, a machine's removal beside an activation, a machine's own successor,
//! a capsule sealed apart from a retirement, and the first generation.

use crate::acts::*;
use crate::tests::{PLAIN, World, word};
use crate::tests_key_records::{THIRD_PART, escrow, stated, state};
use crate::*;
use core_decls::grant::Holder;
use core_grant::fold::{Give, act_kinds as grant_kinds};
use core_grant::{GrantKind, Reach};
use core_people::{ActDraft, PersonKind};
use core_vault::{Ancestry, SignedAct};
use std::collections::BTreeSet;

/// Folds one act with the Owner verdict the Gate judged at the act's parents handed in, beside the
/// people and the Grants as they are NOW in the world.
fn fold_with_verdict(w: &mut World, all: &Ancestry, act: &SignedAct, acts_as_owner: bool) -> Result<(), core_base::register::Refusal> {
    let h = Handed { signer_acts_as_owner: acts_as_owner, ..Handed::new(w.rooting, &w.people, &w.grants, all) };
    fold_act(&mut w.part, act, &h)
}

/// Both readers' first line: an Owner-only act of a key record is judged by the Owner verdict at
/// the act's parents, never by the membership or the Grants of now. A member publishes an escrow
/// record apart from the Owner's Grant that makes that member an Owner: the publication counts for
/// nothing whichever of the two is folded first.
#[test]
fn a_members_key_record_made_apart_from_the_grant_that_makes_them_an_owner_counts_for_nothing_in_both_orders() {
    let mut ends = Vec::new();
    for grant_first in [true, false] {
        let mut w = World::start_a();
        let owner = w.owner_key.clone();
        let (member, member_key) = w.member(b"a member", PersonKind::Human);
        let base = w.head.unwrap();
        let give = Give::new(Holder::person(member.0), Some(core_grant::roles::OWNER), BTreeSet::new(), Reach::Vault, GrantKind::Ordinary);
        let give = w.sign(&owner, ActDraft::of(grant_kinds::GIVE, &give), vec![base], 20);
        let record = stated(&w, escrow(), THIRD_PART, 1, b"a key the member vouches for");
        let publish = w.sign(&member_key, key_record_draft(&record), vec![base], 20);
        let all = Ancestry::of(w.acts.iter().chain([&give, &publish]));
        if grant_first {
            w.fold_grant(&give).unwrap();
            assert!(core_grant::is_owner(member, &w.grants, &w.people), "by the Grants of now the member is an Owner");
        }
        // At the publication's parents the member held no Owner's Grant: the Gate's verdict is no.
        assert_eq!(word(fold_with_verdict(&mut w, &all, &publish, false)), words::KEY_SIGNER_NOT_ON_TRUST_PATH, "grant first: {grant_first}");
        if !grant_first {
            w.fold_grant(&give).unwrap();
        }
        assert_eq!(state(&w, &record), KeyRecordState::NotPublished);
        // Written after the Grant, with the verdict the Gate gives there, the same person's act counts.
        let later = w.sign(&member_key, key_record_draft(&record), vec![give.id(), publish.id()], 21);
        let all = Ancestry::of(w.acts.iter().chain([&publish, &later]));
        fold_with_verdict(&mut w, &all, &later, true).unwrap();
        assert_eq!(state(&w, &record), KeyRecordState::Staged);
        ends.push(w.part.key_records_of(&escrow()).into_iter().map(|r| (r.id, r.state)).collect::<Vec<_>>());
    }
    assert_eq!(ends[0], ends[1]);
}

/// The first reader's second line (card T24): a person who is an Owner by the Grants, proved by a
/// key that is not owner-grade, gets the verdict "no" from the Gate, and no Owner-only act of a key
/// record counts: not a publication for an escrow holder, not making a record active, not a
/// retirement. With no verdict handed in at all, the same.
#[test]
fn an_owners_key_that_is_not_owner_grade_signs_no_owner_only_act_of_a_key_record() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let record = stated(&w, escrow(), THIRD_PART, 1, b"a key handed over");
    let publish = w.sign_next(&owner, key_record_draft(&record));
    let all = w.ancestry_with(&publish);
    assert!(w.acts_as_owner(&publish), "by the people and the Grants of now the signer is an Owner");
    assert_eq!(word(fold_with_verdict(&mut w, &all, &publish, false)), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    let nothing_handed = Handed::new(w.rooting, &w.people, &w.grants, &all);
    assert_eq!(word(fold_act(&mut w.part, &publish, &nothing_handed)), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    w.fold(&publish, PLAIN).unwrap();
    for draft in [key_activation_draft(record.id()), key_retirement_draft(record.id())] {
        let act = w.sign_next(&owner, draft);
        let all = w.ancestry_with(&act);
        let live = LiveCapsules { at: act.body.parents.iter().copied().collect(), records: BTreeSet::new() };
        let h = Handed { live_capsules: Some(&live), ..Handed::new(w.rooting, &w.people, &w.grants, &all) };
        assert_eq!(word(fold_act(&mut w.part, &act, &h)), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    }
    assert_eq!(state(&w, &record), KeyRecordState::Staged);
}
