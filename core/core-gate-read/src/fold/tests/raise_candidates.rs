//! The third reading of the join, its MED at fold.rs:1255: the Owner keys a raise of the signature line asks are the
//! raise's OWN, candidates and all. A key, or an Owner's Grant, ended by an act BESIDE the raise (neither saw the
//! other) reaches the raise (card T2: an end reaches every act it had not seen), whichever the fold meets first and
//! after a refold. Before the mend the candidates were People's and Grant's state as folded so far: with the ended key
//! unpinned, the raise counted where the end came first and counted for nothing where it came second.

use super::policy_line::{dual_act, in_both_orders_of, policy_tables, root_pinned};
use super::*;
use core_secret::policy::Policy;

/// Start A with the root pinned, and a second person made an Owner whose kit enrolled a key of owner grade that holds
/// NO pins. Gives the machine, the signers, that person, their unpinned key, the give of their Owner's role, and
/// every act in order.
fn an_owner_with_an_unpinned_key() -> (TestMachine, StartA, PersonId, PublicKey, SignedAct, Vec<SignedAct>) {
    let mut m = TestMachine::new(&policy_tables(), false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    let mut base = a.acts.clone();
    base.push(root_pinned(&mut a, &mut m));
    let person = PersonId::of(&[b"an Owner whose key holds no pins"]);
    let admitted = Admitted { person, kind: PersonKind::Human, invitation: None, rooting: false, first: false };
    let admit = a.s.next(&m, &a.owner, a.vault, KIND_PERSON_ADMITTED, bytes(&admitted));
    assert_eq!(m.take(&admit), FoldOutcome::Counted);
    base.push(admit);
    let (key, give, acts) = made_an_owner_with_an_owner_key(&mut a, &mut m, person);
    base.extend(acts);
    let key = a.s.ks.public(&key).expect("a key of this test");
    (m, a, person, key, give, base)
}

fn raise() -> Policy {
    Policy { signed_as: 2, ..Policy::default_of_the_build().next_revision() }
}

/// The unpinned Owner key is REMOVED by an act beside the raise: the removal reaches the raise, the key is not asked,
/// and the raise counts in every order of arrival, for both orders of the two acts' ids (`in_both_orders_of`), and
/// after a refold (`every_arrival_order_on` reopens each machine).
#[test]
fn a_key_ended_beside_the_raise_changes_no_verdict_in_any_order_or_at_a_refold() {
    in_both_orders_of(|| {
        let (m, mut a, person, key, _, base) = an_owner_with_an_unpinned_key();
        let heads = log::heads(&m.view());
        let owner = a.owner;
        // Signed by the first Owner's kit: the root signs the raise, and one key's two acts are never beside each other.
        let removal = as_the_kit(&mut a, KIND_KEY_REMOVED, bytes(&KeyRemoval { person, key }), heads.clone());
        let raised = dual_act(&mut a, &owner, &raise(), &[], heads);
        let m = every_arrival_order_on(&policy_tables(), &base, &[raised.clone(), removal.clone()]);
        assert_eq!(log::verdict(&m.view(), &removal.id()), Some(Verdict::Proved), "the removal is proved");
        assert_eq!(log::verdict(&m.view(), &raised.id()), Some(Verdict::Counted), "the removed key is not asked by the raise it reached");
        (raised.id(), removal.id())
    });
}

/// The unpinned key's person loses the Owner's role by a take-back BESIDE the raise: the end of the Grant reaches the
/// raise, the person was no Owner for it, and the raise counts in every order and after a refold.
#[test]
fn an_owners_grant_ended_beside_the_raise_changes_no_verdict_in_any_order_or_at_a_refold() {
    in_both_orders_of(|| {
        let (m, mut a, _, _, give, base) = an_owner_with_an_unpinned_key();
        let heads = log::heads(&m.view());
        let owner = a.owner;
        // Signed by the first Owner's kit: the root signs the raise, and one key's two acts are never beside each other.
        let take_back = as_the_kit(&mut a, grant_kinds::TAKE_BACK, grant_payload(&TakeBack { grant: GrantId::of(&[&give.id().0.to_stored()]) }), heads.clone());
        let raised = dual_act(&mut a, &owner, &raise(), &[], heads);
        let m = every_arrival_order_on(&policy_tables(), &base, &[raised.clone(), take_back.clone()]);
        assert_eq!(log::verdict(&m.view(), &take_back.id()), Some(Verdict::Proved), "the take-back is proved");
        assert_eq!(log::verdict(&m.view(), &raised.id()), Some(Verdict::Counted), "the person the take-back reached is no Owner for the raise");
        (raised.id(), take_back.id())
    });
}
