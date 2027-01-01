use crate::acts::*;
use crate::tests::{World, word};
use crate::*;
use core_base::register::{Name, Refusal};
use core_secret::AlgorithmId;
use core_vault::SignedAct;

/// A made-up id of a third part: Machine knows no algorithm by its id.
pub(crate) const THIRD_PART: AlgorithmId = AlgorithmId(0x0901);

pub(crate) fn kept() -> Name {
    Name::new("test.kept_for_years")
}

pub(crate) fn escrow() -> Recipient {
    Recipient { role: RecipientRole::Escrow, id: MachineId::of(&[b"the escrow holder"]).0 }
}

pub(crate) fn stated(w: &World, recipient: Recipient, algorithm: AlgorithmId, generation: u64, key: &[u8]) -> KeyStated {
    KeyStated { vault: w.vault, recipient, purpose: kept(), algorithm, material: KeyMaterial::Bytes(key.to_vec()), generation }
}

/// Folds with the inventory's answer handed in at the act's parents: the records a live capsule names.
pub(crate) fn fold_with_live(w: &mut World, act: &SignedAct, named: &[KeyRecordId]) -> Result<(), Refusal> {
    let ancestry = w.ancestry_with(act);
    let live = LiveCapsules { at: act.body.parents.iter().copied().collect(), records: named.iter().copied().collect() };
    let h = Handed { live_capsules: Some(&live), signer_acts_as_owner: w.acts_as_owner(act), ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    fold_act(&mut w.part, act, &h)?;
    w.seen(act);
    Ok(())
}

fn state(w: &World, record: &KeyStated) -> KeyRecordState {
    w.part.key_record(&record.id()).map(|r| r.state).unwrap_or(KeyRecordState::NotPublished)
}

#[test]
fn the_key_record_life_has_no_faults_and_ends_at_retired() {
    assert!(KEY_RECORD_LIFE.faults(KEY_RECORD_INVARIANTS).is_empty(), "{:?}", KEY_RECORD_LIFE.faults(KEY_RECORD_INVARIANTS));
    assert!(KEY_RECORD_LIFE.rows.iter().all(|row| !row.keeps.is_empty()));
    assert!(KEY_RECORD_LIFE.is_end(KeyRecordState::Retired));
    use KeyRecordState::*;
    let order = [NotPublished, Staged, Active, OpeningOnly, Retired];
    let rank = |s| order.iter().position(|&state| state == s).unwrap();
    assert!(KEY_RECORD_LIFE.rows.iter().all(|row| rank(row.from) < rank(row.to)));
}

#[test]
fn retiring_a_record_that_a_live_capsule_still_names_is_refused() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (one, two) = rotate_escrow(&mut w);
    assert_eq!((state(&w, &one), state(&w, &two)), (KeyRecordState::OpeningOnly, KeyRecordState::Active));
    let retire = w.sign_next(&owner, key_retirement_draft(one.id()));
    assert_eq!(word(fold_with_live(&mut w, &retire, &[one.id()])), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
    assert_eq!(word(w.fold(&retire)), words::KEY_RECORD_INVENTORY_NOT_HANDED, "nobody looked: the refusal does not say a capsule names it");
    let ancestry = w.ancestry_with(&retire);
    let elsewhere = LiveCapsules::default();
    let h = Handed { live_capsules: Some(&elsewhere), signer_acts_as_owner: true, ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    assert_eq!(word(fold_act(&mut w.part, &retire, &h)), words::KEY_RECORD_INVENTORY_NOT_HANDED);
    assert_eq!(state(&w, &one), KeyRecordState::OpeningOnly);
    fold_with_live(&mut w, &retire, &[two.id()]).unwrap();
    let gone = w.part.key_record(&one.id()).unwrap();
    assert!(gone.state == KeyRecordState::Retired && !gone.opens(&LiveCapsules::default()));
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), THIRD_PART).map(|r| r.id), Some(two.id()));
    assert_eq!(word(w.submit(&owner, key_activation_draft(one.id()))), words::KEY_RECORD_NOT_STAGED);
    // R3: "a revoked predecessor presented again" is refused.
    assert_eq!(word(w.submit(&owner, key_record_draft(&one))), words::KEY_GENERATION_NOT_HIGHER);
    // Rotation drill 7b requires releasing the last live capsule before retirement.
    let withdraw = w.sign_next(&owner, key_retirement_draft(two.id()));
    assert_eq!(word(fold_with_live(&mut w, &withdraw, &[two.id()])), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
    assert_eq!(state(&w, &two), KeyRecordState::Active);
    fold_with_live(&mut w, &withdraw, &[]).unwrap();
    assert_eq!((state(&w, &one), state(&w, &two)), (KeyRecordState::Retired, KeyRecordState::Retired));
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), THIRD_PART), None);
    let three = stated(&w, escrow(), THIRD_PART, 3, b"key three");
    for draft in [key_record_draft(&three), key_retirement_draft(three.id())] {
        let a = w.sign_next(&owner, draft);
        fold_with_live(&mut w, &a, &[]).unwrap();
    }
    assert_eq!(word(w.submit(&owner, key_activation_draft(three.id()))), words::KEY_RECORD_NOT_STAGED);
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), THIRD_PART), None);
}

pub(crate) fn rotate_escrow(w: &mut World) -> (KeyStated, KeyStated) {
    let one = stated(w, escrow(), THIRD_PART, 1, b"key one");
    let two = stated(w, escrow(), THIRD_PART, 2, b"key two");
    for key in [&one, &two] {
        for draft in [key_record_draft(key), key_activation_draft(key.id())] {
            w.approve(draft);
        }
    }
    (one, two)
}
