//! A signer must have an owner's key at the chosen parents. Removals signed
//! before either the grant or its revocation still await the owner's ruling.
use super::*;

struct OwnerCase {
    start: Second,
    owner: PersonId,
    owner_key: PublicKey,
    before_grant: usize,
}

fn admin_and_owner() -> OwnerCase {
    let mut start = second();
    let Second { m, a, p2, acts, .. } = &mut start;
    let owner = PersonId::of(&[b"third"]);
    acts.push(a.give(m, &give_of(Holder::person(*p2), powers::REMOVE)));
    acts.push(a.admit(m, owner, PersonKind::Human));
    let before_grant = acts.len();
    let (key, _, made) = made_an_owner_with_an_owner_key(a, m, owner);
    acts.extend(made);
    assert_eq!(m.folded.owners().len(), 2);
    let owner_key = a.s.ks.public(&key).unwrap();
    OwnerCase {
        start,
        owner,
        owner_key,
        before_grant,
    }
}

impl OwnerCase {
    fn promote_admin(&mut self) -> (KeyHandle, ActId) {
        let Second {
            m, a, p2, k2, acts, ..
        } = &mut self.start;
        let give = a.give(m, &owner_role(*p2));
        let (key, by_kit) = an_owner_key_from_their_kit(a, m, *p2, k2);
        let id = give.id();
        acts.push(give);
        acts.extend(by_kit);
        assert_eq!(m.folded.owners().len(), 3);
        (key, id)
    }
}

fn assert_owner_kept(m: &TestMachine, owner: PersonId, key: PublicKey) {
    assert!(m.folded.people.is_in(&owner));
    assert_eq!(m.folded.people.person_of_key(&key), Some(owner));
    assert_eq!(m.folded.owners().len(), 2);
    assert!(m.folded.owners().contains(&owner));
}

fn refused(m: &TestMachine, act: &SignedAct) {
    assert_eq!(
        log::verdict(&m.view(), &act.id()),
        Some(Verdict::CountsForNothing(
            core_people::words::NOT_AN_OWNER_KEY
        ))
    );
}

fn proved(m: &TestMachine, act: &SignedAct) {
    assert_eq!(log::verdict(&m.view(), &act.id()), Some(Verdict::Proved));
}

#[test]
fn an_owners_put_out_of_an_owner_lands_beside_the_removal_of_its_signers_key_in_every_arrival_order()
 {
    in_both_orders_of(|| {
        let Second {
            mut m,
            mut a,
            p2,
            k2,
            mut acts,
            ..
        } = second();
        let first = first_person();
        acts.push(a.give(&mut m, &owner_role(p2)));
        let (_, to) = a.s.key();
        acts.push(a.submit(
            &mut m,
            core_vault::part::KIND_ROOT_HANDED_ON,
            bytes(&core_vault::part::RootHandedOn { to }),
        ));
        let (key, by_kit) = an_owner_key_from_their_kit(&mut a, &mut m, p2, &k2);
        acts.extend(by_kit);
        let out = a.by_owner(&m, KIND_PERSON_PUT_OUT, put_out(p2));
        let gone = a.s.next(
            &m,
            &key,
            a.vault,
            KIND_KEY_REMOVED,
            removal(first, a.owner_pub),
        );
        let m = every_arrival_order(&acts, &[out.clone(), gone.clone()]);
        proved(&m, &out);
        proved(&m, &gone);
        assert!(m.folded.people.is_in(&first) && !m.folded.people.is_in(&p2));
        assert_eq!(m.folded.people.person_of_key(&a.owner_pub), None);
        assert_eq!(m.folded.owners(), &[first]);
        (out.id(), gone.id())
    });
}

#[test]
#[ignore = "waits for the owner's ruling on removals of one moment"]
fn a_former_owner_signing_at_parents_from_before_the_take_back_reaches_no_owner_in_every_arrival_order()
 {
    in_both_orders_of(|| {
        let mut case = admin_and_owner();
        let (old, give) = case.promote_admin();
        let OwnerCase {
            owner,
            owner_key,
            start: Second {
                m, mut a, p2, acts, ..
            },
            ..
        } = case;
        let revoke = a.by_owner(&m, grant_kinds::TAKE_BACK, revoke_grant(give));
        let out =
            a.s.next(&m, &old, a.vault, KIND_PERSON_PUT_OUT, put_out(owner));
        let gone = a.s.sign(
            &old,
            a.vault,
            KIND_KEY_REMOVED,
            removal(owner, owner_key),
            vec![out.id()],
        );
        let m = every_arrival_order(&acts, &[revoke.clone(), out.clone(), gone.clone()]);
        proved(&m, &revoke);
        refused(&m, &out);
        refused(&m, &gone);
        assert_owner_kept(&m, owner, owner_key);
        assert!(!m.folded.owners().contains(&p2));
        (revoke.id(), out.id())
    });
}

#[test]
#[ignore = "waits for the owner's ruling on removals of one moment"]
fn a_put_out_owner_signing_at_parents_from_before_their_own_put_out_reaches_no_owner_in_both_arrival_orders()
 {
    in_both_orders_of(|| {
        let mut case = admin_and_owner();
        let (old, _) = case.promote_admin();
        let OwnerCase {
            owner,
            owner_key,
            start: Second {
                m, mut a, p2, acts, ..
            },
            ..
        } = case;
        let signer_out = a.by_owner(&m, KIND_PERSON_PUT_OUT, put_out(p2));
        let dated =
            a.s.next(&m, &old, a.vault, KIND_PERSON_PUT_OUT, put_out(owner));
        let m = every_arrival_order(&acts, &[signer_out.clone(), dated.clone()]);
        proved(&m, &signer_out);
        assert_ne!(log::verdict(&m.view(), &dated.id()), Some(Verdict::Proved));
        assert_owner_kept(&m, owner, owner_key);
        assert!(!m.folded.people.is_in(&p2));
        assert!(!m.folded.owners().contains(&p2));
        (signer_out.id(), dated.id())
    });
}

fn before_the_grant(remove_key: bool) {
    in_both_orders_of(|| {
        let OwnerCase {
            owner,
            owner_key,
            before_grant,
            start: Second {
                mut a, k2, acts, ..
            },
        } = admin_and_owner();
        let (base, made) = acts.split_at(before_grant);
        let enrol = &made[0];
        let first = enrol.read::<KeyEnrolment>().unwrap().key;
        let (kind, payload, parents, pos) = if remove_key {
            (KIND_KEY_REMOVED, removal(owner, first), vec![enrol.id()], 1)
        } else {
            (
                KIND_PERSON_PUT_OUT,
                put_out(owner),
                enrol.body.parents.clone(),
                0,
            )
        };
        let dated = a.s.sign(&k2, a.vault, kind, payload, parents);
        for at in [pos, made.len()] {
            let mut m = TestMachine::new(&tables(), false);
            m.take_all(base);
            for act in made[..at].iter().chain([&dated]).chain(&made[at..]) {
                m.take(act);
            }
            assert_same(&opened(&m), &m.folded);
            refused(&m, &dated);
            assert_owner_kept(&m, owner, owner_key);
            assert_eq!(m.folded.people.person_of_key(&first), Some(owner));
        }
        (dated.id(), made[1].id())
    });
}

#[test]
#[ignore = "waits for the owner's ruling on removals of one moment"]
fn a_put_out_signed_at_parents_from_before_the_give_reaches_no_owner_in_both_arrival_orders() {
    before_the_grant(false);
}

#[test]
#[ignore = "waits for the owner's ruling on removals of one moment"]
fn a_key_removal_signed_at_parents_from_before_the_give_reaches_no_key_of_an_owner_in_both_arrival_orders()
 {
    before_the_grant(true);
}

#[test]
#[ignore = "waits for the owner's ruling on removals of one moment"]
fn a_former_owners_take_back_of_an_owners_role_signed_at_parents_from_before_their_own_take_back_reaches_no_owner()
 {
    let mut case = admin_and_owner();
    let owner_grant = case.start.acts[case.before_grant + 1].id();
    let (old, give) = case.promote_admin();
    let OwnerCase {
        owner,
        owner_key,
        start: Second {
            m, mut a, p2, acts, ..
        },
        ..
    } = case;
    let revoke = a.by_owner(&m, grant_kinds::TAKE_BACK, revoke_grant(give));
    let dated = a.s.next(
        &m,
        &old,
        a.vault,
        grant_kinds::TAKE_BACK,
        revoke_grant(owner_grant),
    );
    let m = every_arrival_order(&acts, &[revoke.clone(), dated.clone()]);
    proved(&m, &revoke);
    assert_ne!(log::verdict(&m.view(), &dated.id()), Some(Verdict::Proved));
    assert_owner_kept(&m, owner, owner_key);
    assert!(!m.folded.owners().contains(&p2));
}

#[test]
fn a_former_owner_made_an_admin_reaches_no_owner_with_the_old_owner_key() {
    let mut case = admin_and_owner();
    let (old, give) = case.promote_admin();
    let OwnerCase {
        owner,
        owner_key,
        start: Second {
            mut m, mut a, p2, ..
        },
        ..
    } = case;
    let revoke = a.by_owner(&m, grant_kinds::TAKE_BACK, revoke_grant(give));
    m.take(&revoke);
    proved(&m, &revoke);
    assert_eq!(m.folded.owners().len(), 2);
    assert!(!m.folded.owners().contains(&p2));
    let out =
        a.s.next(&m, &old, a.vault, KIND_PERSON_PUT_OUT, put_out(owner));
    m.take(&out);
    let gone = a.s.next(
        &m,
        &old,
        a.vault,
        KIND_KEY_REMOVED,
        removal(owner, owner_key),
    );
    m.take(&gone);
    refused(&m, &out);
    refused(&m, &gone);
    assert_owner_kept(&m, owner, owner_key);
}
