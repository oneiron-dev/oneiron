//! A recipient's key is a signed record, one per algorithm (the encryption switch, piece 6): the
//! refusals of the swap drill's rule R3, the window, the retirement, the trust path of each kind
//! of recipient, and one set of records in every order of folding.

use crate::acts::*;
use crate::pairing::receiving_key_draft;
use crate::tests::{PLAIN, World, word};
use crate::*;
use core_base::register::{Name, Refusal, WORD_NO_SUCH_MOVE};
use core_grant::Reach;
use core_people::{ActDraft, PersonKind, Rooting};
use core_secret::{AlgorithmId, Keystore};
use core_vault::{ActId, Ancestry, SignedAct, VaultId};
use std::collections::BTreeSet;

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

pub(crate) fn state(w: &World, record: &KeyStated) -> KeyRecordState {
    w.part.key_record(&record.id()).map(|r| r.state).unwrap_or(KeyRecordState::NotPublished)
}

#[test]
fn the_key_record_life_has_no_faults_and_ends_at_retired() {
    assert!(KEY_RECORD_LIFE.faults(KEY_RECORD_INVARIANTS).is_empty(), "{:?}", KEY_RECORD_LIFE.faults(KEY_RECORD_INVARIANTS));
    assert!(KEY_RECORD_LIFE.rows.iter().all(|row| !row.keeps.is_empty()));
    assert!(KEY_RECORD_LIFE.is_end(KeyRecordState::Retired));
    // No row leads back: a record never returns to staged or to active from a later state.
    let rank = |s: KeyRecordState| [KeyRecordState::NotPublished, KeyRecordState::Staged, KeyRecordState::Active, KeyRecordState::OpeningOnly, KeyRecordState::Retired].iter().position(|x| *x == s);
    assert!(KEY_RECORD_LIFE.rows.iter().all(|row| rank(row.from) < rank(row.to)));
}

#[test]
fn retiring_a_record_that_a_live_capsule_still_names_is_refused() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (one, two) = (stated(&w, escrow(), THIRD_PART, 1, b"key one"), stated(&w, escrow(), THIRD_PART, 2, b"key two"));
    for draft in [key_record_draft(&one), key_activation_draft(one.id()), key_record_draft(&two), key_activation_draft(two.id())] {
        let a = w.sign_next(&owner, draft);
        w.fold(&a, PLAIN).unwrap();
    }
    assert_eq!((state(&w, &one), state(&w, &two)), (KeyRecordState::OpeningOnly, KeyRecordState::Active));
    // A live capsule names it; nothing was handed in; the answer was judged at other parents.
    let retire = w.sign_next(&owner, key_retirement_draft(one.id()));
    assert_eq!(word(fold_with_live(&mut w, &retire, &[one.id()])), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
    assert_eq!(word(w.fold(&retire, PLAIN)), words::KEY_RECORD_INVENTORY_NOT_HANDED, "nobody looked: the refusal does not say a capsule names it");
    let ancestry = w.ancestry_with(&retire);
    let elsewhere = LiveCapsules::default();
    let h = Handed { live_capsules: Some(&elsewhere), signer_acts_as_owner: true, ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    assert_eq!(word(fold_act(&mut w.part, &retire, &h)), words::KEY_RECORD_INVENTORY_NOT_HANDED);
    assert_eq!(state(&w, &one), KeyRecordState::OpeningOnly);
    // Wrapped again and proven: no live capsule names it, and it is retired. It opens nothing more.
    fold_with_live(&mut w, &retire, &[two.id()]).unwrap();
    let gone = w.part.key_record(&one.id()).unwrap();
    assert!(gone.state == KeyRecordState::Retired && !gone.opens(&LiveCapsules::default()));
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), THIRD_PART).map(|r| r.id), Some(two.id()));
    let back = w.sign_next(&owner, key_activation_draft(one.id()));
    assert_eq!(word(w.fold(&back, PLAIN)), words::KEY_RECORD_NOT_STAGED);
    // R3: "a revoked predecessor presented again" is refused.
    let again = w.sign_next(&owner, key_record_draft(&one));
    assert_eq!(word(w.fold(&again, PLAIN)), words::KEY_GENERATION_NOT_HIGHER);
    // An algorithm that is withdrawn (the drill, step 7b): its active record has no successor and
    // is retired only after the last capsule that names it was wrapped again; "an earlier
    // retirement is refused". Then nothing is chosen, and the retired generation 1 does not return.
    let withdraw = w.sign_next(&owner, key_retirement_draft(two.id()));
    assert_eq!(word(fold_with_live(&mut w, &withdraw, &[two.id()])), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
    assert_eq!(state(&w, &two), KeyRecordState::Active);
    fold_with_live(&mut w, &withdraw, &[]).unwrap();
    assert_eq!((state(&w, &one), state(&w, &two)), (KeyRecordState::Retired, KeyRecordState::Retired));
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), THIRD_PART), None);
    // A staging taken back is never chosen afterwards, and making it active changes nothing.
    let three = stated(&w, escrow(), THIRD_PART, 3, b"key three");
    for draft in [key_record_draft(&three), key_retirement_draft(three.id())] {
        let a = w.sign_next(&owner, draft);
        fold_with_live(&mut w, &a, &[]).unwrap();
    }
    let late = w.sign_next(&owner, key_activation_draft(three.id()));
    assert_eq!(word(w.fold(&late, PLAIN)), words::KEY_RECORD_NOT_STAGED);
    assert_eq!(w.part.active_key_record(&escrow(), &kept(), THIRD_PART), None);
}

/// Folds `acts` over the world's part in every order that keeps an act after its parents, with the
/// inventory's answer "no live capsule" at each act's parents. Gives the one part, the acts refused
/// and the number of orders folded. No act is ever refused by the life table: the table has a row
/// for every change the facts can make, or an act would count in one order and not in another.
pub(crate) fn fold_in_every_order(w: &World, acts: &[&SignedAct]) -> (MachinePart, BTreeSet<usize>, usize) {
    let all = Ancestry::of(w.acts.iter().chain(acts.iter().copied()));
    let mut ends: Vec<(MachinePart, BTreeSet<usize>)> = Vec::new();
    for order in crate::tests_moment::every_order(acts.len()) {
        let parents_first = order.iter().enumerate().all(|(at, i)| {
            let earlier: BTreeSet<_> = order[..at].iter().map(|j| acts[*j].id()).collect();
            acts[*i].body.parents.iter().all(|p| earlier.contains(p) || !acts.iter().any(|a| a.id() == *p))
        });
        if !parents_first {
            continue;
        }
        let mut part = w.part.clone();
        let mut refused = BTreeSet::new();
        for i in order {
            let live = LiveCapsules { at: acts[i].body.parents.iter().copied().collect(), records: BTreeSet::new() };
            let h = Handed { live_capsules: Some(&live), signer_acts_as_owner: w.acts_as_owner(acts[i]), ..Handed::new(w.rooting, &w.people, &w.grants, &all) };
            if let Err(r) = fold_act(&mut part, acts[i], &h) {
                assert_ne!(r.word, WORD_NO_SUCH_MOVE, "{r:?}");
                refused.insert(i);
            }
        }
        ends.push((part, refused));
    }
    assert!(ends.windows(2).all(|e| e[0] == e[1]), "one part and one set of refused acts in every order");
    let orders = ends.len();
    let (part, refused) = ends.swap_remove(0);
    (part, refused, orders)
}
