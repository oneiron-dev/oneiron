//! Who reaches an Owner, through the Gate's fold (the audit's H4, and the second reading of the first mend):
//! a put-out of an Owner and another person's removal of a key of an Owner count only from an Owner, with an owner
//! key. Each test proves that promise at one door: a holder of the power to remove beside an act of the moment;
//! two proved ends of one moment that the second pass lands; a former Owner's old key. That is the PLAIN case, and
//! it is closed: the signer is judged as an Owner at the act's own parents. The BACK-DATED cases (a removal signed
//! at parents from before the give that made its person an Owner, or from before the take-back that ended its
//! signer's own role) are open: card T2 lands both ends of one moment, and which removals of one moment count
//! waits for the owner's ruling. Their tests are here, ignored with that reason; each fails when run.

use super::*;

fn remove(person: PersonId) -> Vec<u8> {
    bytes(&PutOut { person, how: PutOutHow::Remove })
}

fn owners_role(person: PersonId) -> Vec<u8> {
    grant_payload(&Give { holder: Holder::person(person), role: Some(core_grant::roles::OWNER), powers: BTreeSet::new(), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None })
}

/// [`second`], where the second person holds the power to remove, as an Admin of the default role table does (their
/// key `k2` is of no owner grade), and a third person is an Owner with an owner key who does not hold the root.
struct AdminAndOwner {
    m: TestMachine,
    a: StartA,
    admin: KeyHandle,
    owner: PersonId,
    owner_key: PublicKey,
    acts: Vec<SignedAct>,
    /// The heads of the log before the third person was made an Owner: they were a member there.
    before_the_give: Vec<ActId>,
}

fn an_admin_and_a_second_owner() -> AdminAndOwner {
    let Second { mut m, mut a, p2, k2, mut acts, .. } = second();
    let can_remove = a.s.next(&m, &a.owner, a.vault, grant_kinds::GIVE, give_payload(Holder::person(p2), powers::REMOVE));
    assert_eq!(m.take(&can_remove), FoldOutcome::Counted);
    let owner = PersonId::of(&[b"third"]);
    let admitted = Admitted { person: owner, kind: PersonKind::Human, invitation: None, rooting: false, first: false };
    let admit = a.s.next(&m, &a.owner, a.vault, KIND_PERSON_ADMITTED, bytes(&admitted));
    assert_eq!(m.take(&admit), FoldOutcome::Counted);
    acts.extend([can_remove, admit]);
    let before_the_give = log::heads(&m.view());
    let (key, _, made) = made_an_owner_with_an_owner_key(&mut a, &mut m, owner);
    acts.extend(made);
    assert_eq!(m.folded.owners().len(), 2, "two Owners");
    let owner_key = a.s.ks.public(&key).expect("a key of this test");
    AdminAndOwner { m, a, admin: k2, owner, owner_key, acts, before_the_give }
}

/// The rule for a test that draws new keys: Vault's order breaks a tie of one moment by act id, and the ids are new
/// with each run. So a case whose promise is "the same in either order of the fold" runs until each of the two acts
/// it names (acts of one moment) has come first in that order once.
fn in_both_orders_of(case: impl Fn() -> (ActId, ActId)) {
    let (mut first, mut second) = (false, false);
    for _ in 0..64 {
        let (a, b) = case();
        (first, second) = (first || a < b, second || b < a);
        if first && second {
            return;
        }
    }
    panic!("64 runs with new keys met only one order of the two acts");
}

/// The second reading's third line: the refusal where the Gate really fills "the person is an Owner", for a put-out
/// and for its twin by keys, each of one moment with another act. A holder of the power to remove signs a put-out
/// of an Owner and then the removal of that Owner's key; at the same moment the first Owner gives the Owner one more
/// power. In all six arrival orders both count for nothing with People's word, the Owner is in and holds the key.
#[test]
fn a_put_out_and_a_key_removal_of_an_owner_by_a_holder_of_the_power_count_for_nothing_in_every_arrival_order() {
    let AdminAndOwner { m, mut a, admin, owner, owner_key, acts, .. } = an_admin_and_a_second_owner();
    let heads = log::heads(&m.view());
    let put_out = a.s.sign(&admin, a.vault, KIND_PERSON_PUT_OUT, remove(owner), heads.clone());
    let key_gone = a.s.sign(&admin, a.vault, KIND_KEY_REMOVED, bytes(&KeyRemoval { person: owner, key: owner_key }), vec![put_out.id()]);
    let beside = a.s.sign(&a.owner, a.vault, grant_kinds::GIVE, give_payload(Holder::person(owner), powers::READ), heads);
    let m = every_arrival_order(&acts, &[put_out.clone(), key_gone.clone(), beside.clone()]);
    let not_an_owner_key = Some(Verdict::CountsForNothing(core_people::words::NOT_AN_OWNER_KEY));
    assert_eq!(log::verdict(&m.view(), &put_out.id()), not_an_owner_key);
    assert_eq!(log::verdict(&m.view(), &key_gone.id()), not_an_owner_key);
    assert_eq!(log::verdict(&m.view(), &beside.id()), Some(Verdict::Counted));
    assert!(m.folded.people.is_in(&owner) && m.folded.people.person_of_key(&owner_key) == Some(owner));
    assert_eq!(m.folded.owners().len(), 2);
}

/// The second reading's fourth line: the second pass lands a proved end whose signer an end of the same moment took.
/// Neither Owner holds the root. At one moment the first Owner puts the second out, and the second removes the key
/// that signed that put-out. Each is proved on its own branch; in both arrival orders both land: People's rule
/// refuses the put-out where the removal landed first (its signer's key is gone), and the fold lands it as proved.
#[test]
fn an_owners_put_out_of_an_owner_lands_beside_the_removal_of_its_signers_key_in_every_arrival_order() {
    in_both_orders_of(|| {
        let Second { mut m, mut a, p2, k2, mut acts, .. } = second();
        let first = first_person();
        let give = a.s.next(&m, &a.owner, a.vault, grant_kinds::GIVE, owners_role(p2));
        assert_eq!(m.take(&give), FoldOutcome::Counted);
        let (_, elsewhere) = a.s.key();
        let hand_on = a.s.next(&m, &a.owner, a.vault, core_vault::part::KIND_ROOT_HANDED_ON, bytes(&core_vault::part::RootHandedOn { to: elsewhere }));
        assert_eq!(m.take(&hand_on), FoldOutcome::Counted, "the root is handed on to a key of neither Owner");
        let (k2, by_kit) = an_owner_key_from_their_kit(&mut a, &mut m, p2, &k2);
        acts.extend([vec![give, hand_on], by_kit].concat());
        let heads = log::heads(&m.view());
        let put_out = a.s.sign(&a.owner, a.vault, KIND_PERSON_PUT_OUT, remove(p2), heads.clone());
        let key_gone = a.s.sign(&k2, a.vault, KIND_KEY_REMOVED, bytes(&KeyRemoval { person: first, key: a.owner_pub }), heads);
        let m = every_arrival_order(&acts, &[put_out.clone(), key_gone.clone()]);
        assert_eq!(log::verdict(&m.view(), &put_out.id()), Some(Verdict::Proved));
        assert_eq!(log::verdict(&m.view(), &key_gone.id()), Some(Verdict::Proved));
        assert!(m.folded.people.is_in(&first) && !m.folded.people.is_in(&p2));
        assert_eq!(m.folded.people.person_of_key(&a.owner_pub), None, "the first Owner's key is removed");
        assert_eq!(m.folded.owners(), &[first]);
        (put_out.id(), key_gone.id())
    });
}

/// The second reading's first line, through the Gate: a key keeps its owner grade when its person's role as Owner
/// is taken back. The second person is made an Owner and takes an owner key; the first Owner takes the role back and
/// leaves them the power to remove (an Admin). With the old key they sign a put-out of the third person, an Owner,
/// and the removal of that Owner's key: both count for nothing, and that Owner is in with their key.
#[test]
fn a_former_owner_made_an_admin_reaches_no_owner_with_the_old_owner_key() {
    let AdminAndOwner { mut m, mut a, admin, owner, owner_key, .. } = an_admin_and_a_second_owner();
    let p2 = PersonId::of(&[b"second"]);
    let give = a.s.next(&m, &a.owner, a.vault, grant_kinds::GIVE, owners_role(p2));
    assert_eq!(m.take(&give), FoldOutcome::Counted);
    let (old_key, _) = an_owner_key_from_their_kit(&mut a, &mut m, p2, &admin);
    assert_eq!(m.folded.owners().len(), 3, "three Owners");
    let take_back = TakeBack { grant: GrantId::of(&[&give.id().0.to_stored()]) };
    let take_back = a.s.next(&m, &a.owner, a.vault, grant_kinds::TAKE_BACK, grant_payload(&take_back));
    m.take(&take_back);
    assert_eq!(log::verdict(&m.view(), &take_back.id()), Some(Verdict::Proved), "the role as Owner is taken back");
    assert!(m.folded.owners().len() == 2 && !m.folded.owners().contains(&p2), "the second person is an Owner no more");
    let put_out = a.s.next(&m, &old_key, a.vault, KIND_PERSON_PUT_OUT, remove(owner));
    m.take(&put_out);
    let key_gone = a.s.next(&m, &old_key, a.vault, KIND_KEY_REMOVED, bytes(&KeyRemoval { person: owner, key: owner_key }));
    m.take(&key_gone);
    let not_an_owner_key = Some(Verdict::CountsForNothing(core_people::words::NOT_AN_OWNER_KEY));
    assert_eq!(log::verdict(&m.view(), &put_out.id()), not_an_owner_key);
    assert_eq!(log::verdict(&m.view(), &key_gone.id()), not_an_owner_key);
    assert!(m.folded.people.is_in(&owner) && m.folded.people.person_of_key(&owner_key) == Some(owner));
    assert_same(&opened(&m), &m.folded);
}

/// The second reading of the mend above: the former Owner signs at parents from BEFORE the take-back. There they are
/// an Owner with an owner key, so the put-out of the third person, an Owner, and the removal of that Owner's key are
/// each proved on their own branch. Where they land the signer is an Owner no more: in every arrival order with the
/// take-back both count for nothing with People's word, the Owner is in with their key, and the take-back stands.
#[test]
#[ignore = "waits for the owner's ruling on removals of one moment"]
fn a_former_owner_signing_at_parents_from_before_the_take_back_reaches_no_owner_in_every_arrival_order() {
    in_both_orders_of(|| {
        let AdminAndOwner { mut m, mut a, admin, owner, owner_key, mut acts, .. } = an_admin_and_a_second_owner();
        let p2 = PersonId::of(&[b"second"]);
        let give = a.s.next(&m, &a.owner, a.vault, grant_kinds::GIVE, owners_role(p2));
        assert_eq!(m.take(&give), FoldOutcome::Counted);
        let (old_key, by_kit) = an_owner_key_from_their_kit(&mut a, &mut m, p2, &admin);
        acts.extend([vec![give.clone()], by_kit].concat());
        assert_eq!(m.folded.owners().len(), 3, "three Owners");
        let before_the_take_back = log::heads(&m.view());
        let take_back = a.s.sign(&a.owner, a.vault, grant_kinds::TAKE_BACK, grant_payload(&TakeBack { grant: GrantId::of(&[&give.id().0.to_stored()]) }), before_the_take_back.clone());
        let put_out = a.s.sign(&old_key, a.vault, KIND_PERSON_PUT_OUT, remove(owner), before_the_take_back);
        // A signer's second act builds on its first: the removal of the key has seen the put-out and nothing later.
        let key_gone = a.s.sign(&old_key, a.vault, KIND_KEY_REMOVED, bytes(&KeyRemoval { person: owner, key: owner_key }), vec![put_out.id()]);
        let m = every_arrival_order(&acts, &[take_back.clone(), put_out.clone(), key_gone.clone()]);
        let not_an_owner_key = Some(Verdict::CountsForNothing(core_people::words::NOT_AN_OWNER_KEY));
        assert_eq!(log::verdict(&m.view(), &take_back.id()), Some(Verdict::Proved), "the role as Owner is taken back");
        assert_eq!(log::verdict(&m.view(), &put_out.id()), not_an_owner_key);
        assert_eq!(log::verdict(&m.view(), &key_gone.id()), not_an_owner_key);
        assert!(m.folded.people.is_in(&owner) && m.folded.people.person_of_key(&owner_key) == Some(owner));
        assert!(m.folded.owners().len() == 2 && !m.folded.owners().contains(&p2), "two Owners, and the signer is none of them");
        (take_back.id(), put_out.id())
    });
}

/// The put-out twin of the test above: its signer is not an Owner whose role was taken back, they are PUT OUT. The
/// first Owner puts the second person, an Owner, out; at parents from before that put-out the second person, with
/// their owner key, puts the third person, an Owner, out. Each is an end proved on its own branch. Where it lands
/// its signer is in the vault no more: in both arrival orders the put-out person's put-out reaches no Owner, the
/// third person is in and an Owner, and the second is out.
#[test]
#[ignore = "waits for the owner's ruling on removals of one moment"]
fn a_put_out_owner_signing_at_parents_from_before_their_own_put_out_reaches_no_owner_in_both_arrival_orders() {
    in_both_orders_of(|| {
        let AdminAndOwner { mut m, mut a, admin, owner, mut acts, .. } = an_admin_and_a_second_owner();
        let p2 = PersonId::of(&[b"second"]);
        let give = a.s.next(&m, &a.owner, a.vault, grant_kinds::GIVE, owners_role(p2));
        assert_eq!(m.take(&give), FoldOutcome::Counted);
        let (old_key, by_kit) = an_owner_key_from_their_kit(&mut a, &mut m, p2, &admin);
        acts.extend([vec![give], by_kit].concat());
        assert_eq!(m.folded.owners().len(), 3, "three Owners");
        let before_the_put_out = log::heads(&m.view());
        let signer_out = a.s.sign(&a.owner, a.vault, KIND_PERSON_PUT_OUT, remove(p2), before_the_put_out.clone());
        let back_dated = a.s.sign(&old_key, a.vault, KIND_PERSON_PUT_OUT, remove(owner), before_the_put_out);
        let m = every_arrival_order(&acts, &[signer_out.clone(), back_dated.clone()]);
        assert_eq!(log::verdict(&m.view(), &signer_out.id()), Some(Verdict::Proved), "the second person is put out");
        assert_ne!(log::verdict(&m.view(), &back_dated.id()), Some(Verdict::Proved), "the put-out person's put-out does not land on an Owner");
        assert!(m.folded.people.is_in(&owner) && !m.folded.people.is_in(&p2), "the third person is in, the second is out");
        assert!(m.folded.owners().contains(&owner) && !m.folded.owners().contains(&p2), "the third person is still an Owner, the second is none");
        (signer_out.id(), back_dated.id())
    });
}

/// The other side of the rule: a removal is judged against the state it LANDS on, never against what was written
/// after it. An Owner with an owner key puts the third person, an Owner, out, beside an act of the same moment (so
/// the put-out stands after the trunk); the first Owner, who has seen the put-out, then takes that signer's role as
/// Owner back. The put-out stands in every arrival order: the Owner it reached is out, and one Owner is left.
#[test]
fn an_owners_put_out_of_an_owner_stands_when_the_signers_role_is_taken_back_after_it() {
    in_both_orders_of(|| {
        let AdminAndOwner { mut m, mut a, admin, owner, mut acts, .. } = an_admin_and_a_second_owner();
        let p2 = PersonId::of(&[b"second"]);
        let give = a.s.next(&m, &a.owner, a.vault, grant_kinds::GIVE, owners_role(p2));
        assert_eq!(m.take(&give), FoldOutcome::Counted);
        let (owner_key_of_p2, by_kit) = an_owner_key_from_their_kit(&mut a, &mut m, p2, &admin);
        acts.extend([vec![give.clone()], by_kit].concat());
        let heads = log::heads(&m.view());
        let put_out = a.s.sign(&owner_key_of_p2, a.vault, KIND_PERSON_PUT_OUT, remove(owner), heads.clone());
        let beside = a.s.sign(&a.owner, a.vault, grant_kinds::GIVE, give_payload(Holder::person(p2), powers::READ), heads);
        let take_back = a.s.sign(&a.owner, a.vault, grant_kinds::TAKE_BACK, grant_payload(&TakeBack { grant: GrantId::of(&[&give.id().0.to_stored()]) }), vec![put_out.id(), beside.id()]);
        let m = every_arrival_order(&acts, &[put_out.clone(), beside.clone(), take_back.clone()]);
        assert_eq!(log::verdict(&m.view(), &put_out.id()), Some(Verdict::Proved), "the put-out held where it landed");
        assert_eq!(log::verdict(&m.view(), &take_back.id()), Some(Verdict::Proved));
        assert!(!m.folded.people.is_in(&owner), "the Owner it reached is out");
        assert_eq!(m.folded.owners(), &[first_person()], "and the signer is an Owner no more");
        (put_out.id(), beside.id())
    });
}

/// The second reading's second line: the signer of an end picks its parents, and an end is proved on its own branch.
/// A holder of the power to remove signs the removal of the third person at parents from BEFORE the give that made
/// them an Owner: there they are a member, and the removal is proved. It must not land on the Owner: in both arrival
/// orders (the removal last; the removal before the give and the Owner's own acts) it counts for nothing with
/// People's word, the Owner is in, and their acts that the removal had not seen still count.
#[test]
#[ignore = "waits for the owner's ruling on removals of one moment"]
fn a_put_out_signed_at_parents_from_before_the_give_reaches_no_owner_in_both_arrival_orders() {
    in_both_orders_of(|| {
        let AdminAndOwner { m, mut a, admin, owner, owner_key, acts, before_the_give } = an_admin_and_a_second_owner();
        let back_dated = a.s.sign(&admin, a.vault, KIND_PERSON_PUT_OUT, remove(owner), before_the_give.clone());
        let before = acts.iter().position(|act| act.body.parents == before_the_give).expect("the first act after those heads");
        let (base, made) = acts.split_at(before);
        let arrivals: [Vec<&SignedAct>; 2] = [made.iter().chain([&back_dated]).collect(), [&back_dated].into_iter().chain(made).collect()];
        drop(m);
        for (n, arrival) in arrivals.iter().enumerate() {
            let mut m = TestMachine::new(&tables(), false);
            m.take_all(base);
            for act in arrival {
                m.take(act);
            }
            assert_same(&opened(&m), &m.folded);
            assert_eq!(log::verdict(&m.view(), &back_dated.id()), Some(Verdict::CountsForNothing(core_people::words::NOT_AN_OWNER_KEY)), "arrival {n}");
            assert!(m.folded.people.is_in(&owner), "the Owner is in, arrival {n}");
            assert_eq!(m.folded.owners().len(), 2, "two Owners, arrival {n}");
            assert_eq!(m.folded.people.person_of_key(&owner_key), Some(owner), "the Owner's own acts count, arrival {n}");
        }
        (back_dated.id(), made[1].id())
    });
}

/// The twin of the test above, by keys. A holder of the power to remove signs the removal of the third person's
/// first key at parents from before the give that made them an Owner: there it is a member's key, and the removal
/// is proved. With that key the Owner set their recovery root, and by that root's kit they took their owner key:
/// the removal had seen neither, so it would reach both and leave the Owner with no key. In both arrival orders it
/// counts for nothing with People's word and the Owner holds both keys.
#[test]
#[ignore = "waits for the owner's ruling on removals of one moment"]
fn a_key_removal_signed_at_parents_from_before_the_give_reaches_no_key_of_an_owner_in_both_arrival_orders() {
    in_both_orders_of(|| {
        let AdminAndOwner { m, mut a, admin, owner, owner_key, acts, before_the_give } = an_admin_and_a_second_owner();
        let before = acts.iter().position(|act| act.body.parents == before_the_give).expect("the first act after those heads");
        let (base, made) = acts.split_at(before);
        // The Owner binds the person's first key; the give comes after it.
        let first_key = made[0].read::<KeyEnrolment>().expect("the enrolment of the first key").key;
        let back_dated = a.s.sign(&admin, a.vault, KIND_KEY_REMOVED, bytes(&KeyRemoval { person: owner, key: first_key }), vec![made[0].id()]);
        let arrivals: [Vec<&SignedAct>; 2] = [made.iter().chain([&back_dated]).collect(), [&made[0], &back_dated].into_iter().chain(&made[1..]).collect()];
        drop(m);
        for (n, arrival) in arrivals.iter().enumerate() {
            let mut m = TestMachine::new(&tables(), false);
            m.take_all(base);
            for act in arrival {
                m.take(act);
            }
            assert_same(&opened(&m), &m.folded);
            assert_eq!(log::verdict(&m.view(), &back_dated.id()), Some(Verdict::CountsForNothing(core_people::words::NOT_AN_OWNER_KEY)), "arrival {n}");
            assert_eq!(m.folded.people.person_of_key(&first_key), Some(owner), "the Owner's first key stands, arrival {n}");
            assert_eq!(m.folded.people.person_of_key(&owner_key), Some(owner), "the Owner's owner key stands, arrival {n}");
            assert_eq!(m.folded.owners().len(), 2, "two Owners, arrival {n}");
        }
        (back_dated.id(), made[1].id())
    });
}

/// The same door on GRANT's side, open and shown here: not a put-out, the take-back of an Owner's ROLE. The first
/// Owner takes the second person's role as Owner back; at parents from before that take-back the second person
/// takes back the role of the third, an Owner. Each is an end of Grant's, proved on its own branch, and card T2
/// lands both ends of one moment: the third person is an Owner no more. The fold judges People's removals
/// where they land; whether a take-back of an Owner's role is judged so too is a ruling this test waits for.
#[test]
#[ignore = "waits for the owner's ruling on removals of one moment"]
fn a_former_owners_take_back_of_an_owners_role_signed_at_parents_from_before_their_own_take_back_reaches_no_owner() {
    let AdminAndOwner { mut m, mut a, admin, owner, mut acts, before_the_give, .. } = an_admin_and_a_second_owner();
    let before = acts.iter().position(|act| act.body.parents == before_the_give).expect("the first act after those heads");
    // After the enrolment of the third person's first key comes the give of their role as Owner.
    let owners_give = acts[before + 1].id();
    let p2 = PersonId::of(&[b"second"]);
    let give = a.s.next(&m, &a.owner, a.vault, grant_kinds::GIVE, owners_role(p2));
    assert_eq!(m.take(&give), FoldOutcome::Counted);
    let (old_key, by_kit) = an_owner_key_from_their_kit(&mut a, &mut m, p2, &admin);
    acts.extend([vec![give.clone()], by_kit].concat());
    let heads = log::heads(&m.view());
    let take_back = a.s.sign(&a.owner, a.vault, grant_kinds::TAKE_BACK, grant_payload(&TakeBack { grant: GrantId::of(&[&give.id().0.to_stored()]) }), heads.clone());
    let back_dated = a.s.sign(&old_key, a.vault, grant_kinds::TAKE_BACK, grant_payload(&TakeBack { grant: GrantId::of(&[&owners_give.0.to_stored()]) }), heads);
    let m = every_arrival_order(&acts, &[take_back.clone(), back_dated.clone()]);
    assert_eq!(log::verdict(&m.view(), &take_back.id()), Some(Verdict::Proved), "the second person's role as Owner is taken back");
    assert_ne!(log::verdict(&m.view(), &back_dated.id()), Some(Verdict::Proved), "the former Owner's take-back does not land on an Owner");
    assert!(m.folded.owners().contains(&owner) && !m.folded.owners().contains(&p2), "the third person is still an Owner, the second is none");
}
