//! The key records after their two readings (the encryption switch, piece 6, second run): who may
//! sign an Owner-only act, a machine's removal beside an activation, a machine's own successor,
//! a capsule sealed apart from a retirement, and the first generation.

use crate::acts::*;
use crate::tests::{PLAIN, World, word};
use crate::tests_key_records::{THIRD_PART, escrow, fold_in_every_order, fold_with_live, kept, stated, state};
use crate::*;
use core_decls::grant::Holder;
use core_grant::fold::{Give, act_kinds as grant_kinds};
use core_grant::{GrantKind, Reach};
use core_people::{ActDraft, PersonKind};
use core_secret::{AlgorithmId, KeyRecordsToOpen, Keystore, NamedRecord};
use core_vault::{Ancestry, SignedAct};
use std::collections::BTreeSet;

/// Folds one act with the Owner verdict the Gate judged at the act's parents handed in, beside the
/// people and the Grants as they are NOW in the world.
fn fold_with_verdict(w: &mut World, all: &Ancestry, act: &SignedAct, acts_as_owner: bool) -> Result<(), core_base::register::Refusal> {
    let h = Handed { signer_acts_as_owner: acts_as_owner, ..Handed::new(w.rooting, &w.people, &w.grants, all) };
    fold_act(&mut w.part, act, &h)
}

/// What an open resolves a capsule's 16 bytes to: the one record of that recipient whose statement
/// has this digest. Two acts made apart that state the same record give one record and one
/// reference (the reference is of the statement, not of a signed act).
#[test]
fn a_capsules_reference_finds_the_one_record_of_its_recipient() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let second = w.second_owner_key();
    let record = stated(&w, escrow(), THIRD_PART, 1, b"a key handed over");
    let base = w.head.unwrap();
    let (a, b) = (w.sign(&owner, key_record_draft(&record), vec![base], 20), w.sign(&second, key_record_draft(&record), vec![base], 20));
    assert_ne!(a.id(), b.id());
    let (part, refused, _) = fold_in_every_order(&w, &[&a, &b]);
    assert!(refused.is_empty());
    let mut reference = [0u8; 16];
    reference.copy_from_slice(&record.id().0.as_bytes()[..16]);
    let found = part.key_records_of(&escrow());
    assert_eq!(found.len(), 1);
    let found = &found[0];
    assert_eq!((found.id, found.authorised_by, found.reference()), (record.id(), a.id().min(b.id()), reference));
    // The open's own door finds it: staged, so it opens nothing yet; other bytes name no record.
    assert_eq!(part.record_named(escrow().id, reference), NamedRecord::OpensNothing);
    assert_eq!(part.record_named(escrow().id, [0; 16]), NamedRecord::NotTheRecipients);
}
