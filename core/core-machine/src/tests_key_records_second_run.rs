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
use core_secret::{AlgorithmId, Keystore};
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

/// The first reader's third line: making a machine's record active and removing that machine,
/// signed apart by two keys of the Owner, give the same records in both orders. Whether the
/// machine may take the record is judged at the activation's parents, where it was in; a sender
/// still seals nothing to a removed machine.
#[test]
fn an_activation_and_the_removal_of_its_machine_made_apart_give_the_same_records_in_both_orders() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let second = w.second_owner_key();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let me = Recipient::machine(laptop);
    let (record, next) = (stated(&w, me, THIRD_PART, 1, b"the laptop's key"), stated(&w, me, AlgorithmId::X25519, 1, b"one more key"));
    for staged in [&record, &next] {
        let staged = w.sign_next(&laptop_key, key_record_draft(staged));
        w.fold(&staged, PLAIN).unwrap();
    }
    let base = w.head.unwrap();
    let open = w.sign(&owner, key_activation_draft(record.id()), vec![base], 20);
    let end = w.sign(&second, ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }), vec![base], 20);
    // An act that saw the removal makes nothing of that machine's active: there the machine is out.
    let open_after = w.sign(&second, key_activation_draft(next.id()), vec![end.id()], 21);
    let (part, refused, orders) = fold_in_every_order(&w, &[&open, &end, &open_after]);
    assert_eq!((orders, refused), (3, BTreeSet::from([2])), "the two acts made apart count in every order");
    assert_eq!(part.key_record(&record.id()).map(|r| r.state), Some(KeyRecordState::Active));
    assert_eq!(part.key_record(&next.id()).map(|r| r.state), Some(KeyRecordState::Staged));
    assert!(!part.is_in(&laptop));
    assert_eq!(part.active_key_record(&me, &kept(), THIRD_PART), None, "a removed machine is sealed nothing");
}

/// The first reader's fourth line: a machine's own key makes generation 1 active and no later
/// one, also when it had not seen the Owner make generation 1 active. The laptop stages
/// generation 1; apart, the Owner makes it active, and the laptop stages generation 2 and signs
/// its activation. Every act is on its signer's chain. No sender takes generation 2.
#[test]
fn a_machines_own_key_makes_no_generation_after_the_first_active_in_any_order() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let me = Recipient::machine(laptop);
    let (one, two) = (stated(&w, me, THIRD_PART, 1, b"the laptop's key"), stated(&w, me, THIRD_PART, 2, b"the laptop's next key"));
    let staged = w.sign_next(&laptop_key, key_record_draft(&one));
    w.fold(&staged, PLAIN).unwrap();
    let base = w.head.unwrap();
    let by_owner = w.sign(&owner, key_activation_draft(one.id()), vec![base], 20);
    let stage_two = w.sign(&laptop_key, key_record_draft(&two), vec![base], 20);
    let by_itself = w.sign(&laptop_key, key_activation_draft(two.id()), vec![stage_two.id()], 21);
    let (part, refused, orders) = fold_in_every_order(&w, &[&by_owner, &stage_two, &by_itself]);
    assert_eq!((orders, refused), (3, BTreeSet::from([2])), "the machine's own activation of generation 2 counts for nothing");
    assert_eq!(part.active_key_record(&me, &kept(), THIRD_PART).map(|r| r.id), Some(one.id()));
    assert_eq!(part.key_record(&two.id()).map(|r| r.state), Some(KeyRecordState::Staged));
    // Without the Owner's act, generation 1 is the machine's own to make active, and 2 still is not.
    let first_by_itself = w.sign(&laptop_key, key_activation_draft(one.id()), vec![by_itself.id()], 22);
    let (part, refused, _) = fold_in_every_order(&w, &[&stage_two, &by_itself, &first_by_itself]);
    assert_eq!(refused, BTreeSet::from([1]));
    assert_eq!(part.active_key_record(&me, &kept(), THIRD_PART).map(|r| r.id), Some(one.id()));
    // The Owner's act makes generation 2 active.
    let by_owner_two = w.sign(&owner, key_activation_draft(two.id()), vec![by_owner.id(), stage_two.id()], 23);
    let (part, refused, _) = fold_in_every_order(&w, &[&by_owner, &stage_two, &by_owner_two]);
    assert!(refused.is_empty());
    assert_eq!(part.active_key_record(&me, &kept(), THIRD_PART).map(|r| r.id), Some(two.id()));
}

/// The second reader's first line. A retirement is judged where it was written, so a capsule that
/// another machine sealed apart from it, to the record that machine still saw as active, arrives
/// under a record that is already retired. It opens all the same, in both orders (the capsule
/// after the retirement on the machine that retired; the retirement after the capsule on the
/// machine that sealed), until it is wrapped again: a reader asks `opens` with the inventory's
/// answer at its own head, and nothing answers by the state alone.
#[test]
fn a_capsule_sealed_apart_from_a_retirement_opens_under_the_retired_record_until_it_is_wrapped_again() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (one, two) = (stated(&w, escrow(), THIRD_PART, 1, b"key one"), stated(&w, escrow(), THIRD_PART, 2, b"key two"));
    for draft in [key_record_draft(&one), key_activation_draft(one.id())] {
        let a = w.sign_next(&owner, draft);
        w.fold(&a, PLAIN).unwrap();
    }
    let base = w.head.unwrap();
    let stage = w.sign(&owner, key_record_draft(&two), vec![base], 20);
    let open = w.sign(&owner, key_activation_draft(two.id()), vec![stage.id()], 21);
    let retire = w.sign(&owner, key_retirement_draft(one.id()), vec![open.id()], 22);
    let in_force = |records: &[KeyRecordId]| LiveCapsules { at: BTreeSet::from([retire.id()]), records: records.iter().copied().collect() };
    // The sealing machine has not seen generation 2: it takes the active record, generation 1.
    let sealing = w.part.clone();
    let sealed_to = sealing.active_key_record(&escrow(), &kept(), THIRD_PART).unwrap();
    assert_eq!(sealed_to.id, one.id());
    // The retiring machine: the three acts, the retirement judged at its own parents, where no
    // capsule named generation 1. Then the capsule arrives.
    let (retiring, refused, _) = fold_in_every_order(&w, &[&stage, &open, &retire]);
    assert!(refused.is_empty());
    let retired = retiring.key_record(&one.id()).unwrap();
    assert_eq!(retired.state, KeyRecordState::Retired);
    assert!(retired.opens(&in_force(&[one.id()])), "the capsule that arrived after the retirement opens");
    // The sealing machine: the capsule first, then the same three acts. The retirement's answer is
    // the one of its parents on every machine, so it counts here too, and the parts are equal.
    assert!(sealed_to.opens(&in_force(&[one.id()])));
    w.part = sealing;
    let (caught_up, refused, _) = fold_in_every_order(&w, &[&stage, &open, &retire]);
    assert!(refused.is_empty());
    assert_eq!(caught_up, retiring, "one part on both machines");
    assert!(caught_up.key_record(&one.id()).unwrap().opens(&in_force(&[one.id()])), "and the capsule opens after the retirement was folded");
    // Wrapped again to the active record: no live capsule names generation 1, and nothing opens under it.
    assert!(!retired.opens(&in_force(&[two.id()])) && !retired.opens(&in_force(&[])));
    let active = retiring.key_record(&two.id()).unwrap();
    assert!(active.opens(&in_force(&[])), "an active record opens whatever the inventory says");
    // A staged record opens nothing, named or not: no sender takes a staged key.
    let three = stated(&w, escrow(), AlgorithmId::X25519, 1, b"a staged key");
    let staged = KeyRecord { id: three.id(), stated: three.clone(), state: KeyRecordState::Staged, authorised_by: retire.id() };
    assert!(!staged.opens(&in_force(&[three.id()])));
}

/// The first generation of a recipient, purpose and algorithm is 1, and each later record is the
/// next one above the highest its act saw: no record enters at a generation of its choosing, and
/// none can take the highest number there is and leave no successor.
#[test]
fn the_first_generation_is_1_and_a_new_record_is_one_above_the_highest_it_saw() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let refused = |w: &mut World, generation: u64| {
        let a = w.sign_next(&owner, key_record_draft(&stated(w, escrow(), THIRD_PART, generation, b"a key")));
        w.fold(&a, PLAIN).map(|_| generation)
    };
    for generation in [0, 2, u64::MAX] {
        assert_eq!(word(refused(&mut w, generation)), words::KEY_GENERATION_NOT_NEXT, "into an empty slot");
    }
    assert_eq!(refused(&mut w, 1).unwrap(), 1);
    for generation in [3, u64::MAX] {
        assert_eq!(word(refused(&mut w, generation)), words::KEY_GENERATION_NOT_NEXT, "above generation 1");
    }
    assert_eq!(word(refused(&mut w, 0)), words::KEY_GENERATION_NOT_HIGHER);
    assert_eq!(refused(&mut w, 2).unwrap(), 2);
    // A machine's publication of generation 2 written on parents before its own statement of its
    // receiving key saw no record: it counts for nothing in both orders, whatever a log could hold.
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let base = w.head.unwrap();
    let key = Keystore::in_memory().receiving_key().unwrap();
    let said = w.sign(&laptop_key, crate::pairing::receiving_key_draft(laptop, key), vec![base], 20);
    let early = KeyStated { purpose: PURPOSE_RECEIVES_SEALED, ..stated(&w, Recipient::machine(laptop), AlgorithmId::ML_KEM_1024, 2, b"a successor") };
    let early = w.sign(&laptop_key, key_record_draft(&early), vec![base], 20);
    let (part, refused, _) = fold_in_every_order(&w, &[&said, &early]);
    assert_eq!(refused, BTreeSet::from([1]));
    assert!(part.key_records_of(&Recipient::machine(laptop)).iter().all(|r| r.stated.generation == 1 && r.state == KeyRecordState::Active));
}

/// A higher record that was retired while still staged was never active: it does not stand in the
/// way of making the lower one active.
#[test]
fn a_higher_record_retired_while_staged_does_not_stop_a_lower_one_from_becoming_active() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (one, two) = (stated(&w, escrow(), THIRD_PART, 1, b"key one"), stated(&w, escrow(), THIRD_PART, 2, b"key two"));
    for draft in [key_record_draft(&one), key_record_draft(&two), key_retirement_draft(two.id()), key_activation_draft(one.id())] {
        let a = w.sign_next(&owner, draft);
        fold_with_live(&mut w, &a, &[]).unwrap();
    }
    assert_eq!((state(&w, &one), state(&w, &two)), (KeyRecordState::Active, KeyRecordState::Retired));
    // One that WAS active and then retired still counts: generation 1 does not come back behind it.
    let (lower, higher) = (stated(&w, escrow(), AlgorithmId::X25519, 1, b"key one"), stated(&w, escrow(), AlgorithmId::X25519, 2, b"key two"));
    for draft in [key_record_draft(&lower), key_record_draft(&higher), key_activation_draft(higher.id()), key_retirement_draft(higher.id())] {
        let a = w.sign_next(&owner, draft);
        fold_with_live(&mut w, &a, &[]).unwrap();
    }
    let back = w.sign_next(&owner, key_activation_draft(lower.id()));
    assert_eq!(word(w.fold(&back, PLAIN)), words::KEY_GENERATION_NOT_HIGHER);
}

/// The reader of a machine's one receiving key matches its generation-1 RECORD, not the bytes: a
/// generation 2 of one part with the same bytes, made active by the Owner, replaces it. The reader
/// and the hand-over then say what is true: the key was replaced by key records.
#[test]
fn the_receiving_key_is_read_only_while_its_generation_1_records_are_the_active_ones() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let me = Recipient::machine(laptop);
    assert_eq!(word(w.part.receiving_key_or_refusal(&laptop)), words::NO_RECEIVING_KEY);
    let key = Keystore::in_memory().receiving_key().unwrap();
    let said = w.sign_next(&laptop_key, crate::pairing::receiving_key_draft(laptop, key.clone()));
    w.fold(&said, PLAIN).unwrap();
    assert_eq!(w.part.receiving_key_or_refusal(&laptop).unwrap(), &key);
    let [(x25519, same_bytes), _] = key.parts();
    let first = w.part.active_key_record(&me, &PURPOSE_RECEIVES_SEALED, x25519).unwrap();
    let again = KeyStated { generation: 2, ..first.stated.clone() };
    assert_eq!(again.material, KeyMaterial::Bytes(same_bytes));
    let stage = w.sign_next(&laptop_key, key_record_draft(&again));
    w.fold(&stage, PLAIN).unwrap();
    let open = w.sign_next(&owner, key_activation_draft(again.id()));
    w.fold(&open, PLAIN).unwrap();
    assert_eq!(w.part.key_record(&first.id).map(|r| r.state), Some(KeyRecordState::OpeningOnly));
    assert_eq!(w.part.receiving_key(&laptop), None);
    assert_eq!(word(w.part.receiving_key_or_refusal(&laptop)), words::RECEIVING_KEY_REPLACED);
    // The hand-over's word is the same, for a machine an Owner has answered for.
    let answer = w.sign_next(&owner, World::profile(laptop, w.owner, MachineClass::Yours, 1));
    w.fold(&answer, PLAIN).unwrap();
    assert_eq!(word(w.part.next_home(&laptop)), words::RECEIVING_KEY_REPLACED);
}

/// What Secret's policy asks of a recipient's kind (the switch's design, part 6: "the role decides
/// first"): only a machine of the vault is sealed to as "between your machines"; whoever keeps
/// what is sealed for years is sealed to under that class, and an outside key under its own.
#[test]
fn a_recipients_kind_gives_the_class_of_what_is_sealed_to_it() {
    use core_secret::CapsuleClass::{BetweenYourMachines, KeptForYears, ToSomeoneElse};
    let classes = [
        (RecipientRole::Machine, BetweenYourMachines),
        (RecipientRole::RecoveryRoot, KeptForYears),
        (RecipientRole::HostKey, KeptForYears),
        (RecipientRole::Escrow, KeptForYears),
        (RecipientRole::OutsideIntake, ToSomeoneElse),
    ];
    for (role, class) in classes {
        assert_eq!(role.class(), class, "{role:?}");
    }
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
    let found = part.key_record_by_reference(&escrow(), reference).unwrap();
    assert_eq!((found.id, found.authorised_by, found.reference()), (record.id(), a.id().min(b.id()), reference));
    assert_eq!(part.key_records_of(&escrow()).len(), 1);
    let other = Recipient { role: RecipientRole::OutsideIntake, id: escrow().id };
    assert_eq!(part.key_record_by_reference(&other, reference), None, "another recipient's capsule does not find it");
    assert_eq!(part.key_record_by_reference(&escrow(), [0; 16]), None);
}

/// A machine's receiving key is generation 1 of its key records, and a record binds its vault: a
/// statement in an act that names no vault binds nothing, so no key is held beside the records.
#[test]
fn a_receiving_key_stated_in_an_act_that_names_no_vault_binds_nothing() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let draft = crate::pairing::receiving_key_draft(laptop, Keystore::in_memory().receiving_key().unwrap());
    let body = draft.body(None, w.public(&laptop_key), 1, w.head.into_iter().collect(), core_rows::scope::Moment(10));
    let no_vault = SignedAct::sign(body, &w.ks, &laptop_key).unwrap();
    assert_eq!(word(w.fold(&no_vault, PLAIN)), words::KEY_RECORD_OTHER_VAULT);
    assert_eq!(w.part.receiving_key(&laptop), None);
    assert!(w.part.key_records_of(&Recipient::machine(laptop)).is_empty());
}
