//! Card T23, "What a machine's word may do, by default": a sign-in at a machine that signs people
//! in does not stand for an Owner's OWNING. In Grant, owning is a give of the Owner's role and
//! every taking of one; everything else the actor's Grant covers rides the sign-in. And "an
//! invitation to be an Owner asks for a key": the Owner's role is given to a person who holds one.

use super::*;
use core_people::ProvedBy as PeoplesProof;

/// People's own answer, as Grant's fold takes it: `person`, proved the way `by` says.
fn proved(person: PersonId, by: PeoplesProof) -> SignerProves {
    SignerProves::of(Some(core_people::SignerProves { person, by }), || Refusal::new(words::SIGNER_UNKNOWN, "the signer proves nobody"))
}

fn by_key(person: PersonId) -> SignerProves {
    proved(person, PeoplesProof::Key { class: KeyClass::Device, owner_grade: true, limited: false })
}

/// A give of the Owner's role to `person`, as a draft.
fn owners_role_to(person: PersonId) -> ActDraft {
    ActDraft { kind: act_kinds::GIVE, payload: give_of(Holder::person(person), Some(roles::OWNER), &[]) }
}

/// The reader's sequence: Bob holds a key and an account, and Alice's key makes him an Owner. The
/// machine that signs people in then signs, for Bob, an Owner made, Alice's role taken and his own
/// given up. None counts, whichever of it and an act of Alice's own of the same moment folds first.
#[test]
fn t23_a_hosted_sign_in_gives_and_takes_no_owners_role_in_either_order() {
    let mut v = Log::new(&["alice", "bob", "carol", "host"]);
    let (alice, bob, carol) = (v.person("alice"), v.person("bob"), v.holder("carol"));
    let made = v.give("alice", v.holder("bob"), Some(roles::OWNER), &[], vec![v.root]);
    let alices = crate::judge::owner_grant_of(alice, &v.part, &v.people).expect("Alice is the first Owner");
    let owning = [
        v.sign("host", act_kinds::GIVE, give_of(carol, Some(roles::OWNER), &[]), vec![made.id()]),
        v.sign("host", act_kinds::TAKE_BACK, payload(&TakeBack { grant: alices }), vec![made.id()]),
        v.sign("host", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&made) }), vec![made.id()]),
    ];
    let using = v.sign("host", act_kinds::GIVE, give_of(carol, Some(roles::MEMBER), &[]), vec![made.id()]);
    let alice_takes = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&made) }), vec![made.id()]);
    for act in owning.iter().chain([&using, &alice_takes]) {
        v.ancestry.add(act);
    }
    let (signed_in, first_signed_in) = (proved(bob, PeoplesProof::HostedSignIn), proved(bob, PeoplesProof::FirstOwnerSignIn));
    for act in &owning {
        let mut part = v.part.clone();
        assert_eq!(fold_proved(&v, &mut part, act, &signed_in), Err(words::OWNER_KEY_REQUIRED), "the word names the Owner's key");
        assert_eq!(part, v.part, "a refused act changes nothing");
        // Grant reads People's owner-grade and never how the actor was proved: called a key, a proof
        // that is not owner-grade carries no owning act either.
        let not_an_owner_key = proved(bob, PeoplesProof::Key { class: KeyClass::Device, owner_grade: false, limited: false });
        assert_eq!(fold_proved(&v, &mut part, act, &not_an_owner_key), Err(words::OWNER_KEY_REQUIRED));
        // Beside an act of Alice's key that it had not seen: one answer and one state in both orders.
        let fold_in = |order: [(&SignedAct, &SignerProves); 2]| {
            let mut part = v.part.clone();
            let said: BTreeMap<_, _> = order.iter().map(|(act, proves)| (act.id(), fold_proved(&v, &mut part, act, proves))).collect();
            (said, part)
        };
        let (alices_key, first, second) = (by_key(alice), fold_in([(act, &signed_in), (&alice_takes, &by_key(alice))]), fold_in([(&alice_takes, &by_key(alice)), (act, &signed_in)]));
        assert_eq!(first, second, "the same in both orders of folding");
        assert_eq!(first.0[&act.id()], Err(words::OWNER_KEY_REQUIRED));
        assert_eq!(crate::judge::owners(&first.1, &v.people), vec![alice], "Alice's take-back counts and nobody was made an Owner");
        // The same act by a proof that carries owning is judged by Grant's own rules, not refused for the proof.
        for carries in [&alices_key, &first_signed_in] {
            assert_ne!(fold_proved(&v, &mut v.part.clone(), act, carries), Err(words::OWNER_KEY_REQUIRED));
        }
    }
    // Using rides the sign-in: as an Owner, Bob gives a Member's role by the machine's word.
    let mut part = v.part.clone();
    assert_eq!(fold_proved(&v, &mut part, &using, &signed_in), Ok(()));
    assert_eq!(part.grant(&grant_of(&using)).map(|(g, _)| g.giver), Some(Giver::Person(bob)));
}

/// The second reading's sequence on People's own answers. The Owner invites a member who asks for an
/// account, and the root machine signs her accept. "An invitation to be an Owner asks for a key": the
/// Owner's give of the Owner's role to her is refused while she holds no key. With a key she is made
/// an Owner, and the root machine's word for her still makes no Owner: owning asks for her key.
#[test]
fn t23_a_member_with_an_account_and_no_key_is_made_no_owner_and_her_sign_in_makes_none() {
    use core_people::{SignerSeen, whom_signer_proves};
    let (mut v, member, here) = hosted_with_a_member_by_account();
    let host = v.host;
    // The first Owner, by our host's word while the vault holds no owner key, gives her the Owner's role.
    let made = v.sign_draft(&host, owners_role_to(member));
    assert_eq!(v.fold_handed(&made).map_err(|r| r.word), Err(words::OWNER_KEY_REQUIRED));
    assert_eq!(crate::judge::owners(&v.part, &v.people), vec![v.first]);
    // The root machine signs, for her, a give of the Owner's role to another person: People's own
    // answer for that act, folded by Grant.
    let other = PersonId::of(&[b"another person"]);
    v.people.admit(other, PersonKind::Human);
    let by_her_sign_in = |v: &mut HostedVault| {
        let hers = v.sign_for(member, owners_role_to(other));
        let no_ends = BTreeMap::new();
        let seen = SignerSeen::of(&v.people, &hers, &v.ancestry).signing_people_in(Some(here), &no_ends);
        let answer = SignerProves::of(whom_signer_proves(&v.people, &v.rooting, &seen), || Refusal::new(words::SIGNER_UNKNOWN, "the signer proves nobody"));
        assert_eq!(answer, SignerProves::Person { actor: member, by: core_people::HowProved::MachineWord, owner_grade: false });
        let (history, chain) = (v.ancestry.ancestors(&hers.id()), no_chain());
        let mut part = v.part.clone();
        let refused = fold_act_proved(&mut part, &hers, &answer, &v.handed(&history, &chain));
        assert_eq!(part, v.part, "her sign-in makes no Owner");
        refused.map_err(|r| r.word)
    };
    assert_eq!(by_her_sign_in(&mut v), Err(words::OWNER_ONLY), "she is no Owner");
    // With a key of her own bound, the Owner's give of the role to her counts.
    let key = v.ks.generate();
    v.people.bind_key(member, v.ks.public(&key).expect("the key was just made"));
    let made = v.sign_draft(&host, owners_role_to(member));
    v.fold_handed(&made).expect("an Owner is made of a person who holds a key");
    assert_eq!(crate::judge::owners(&v.part, &v.people).len(), 2);
    // An Owner now, and still proved by the machine's word alone: the word names the Owner's key.
    assert_eq!(by_her_sign_in(&mut v), Err(words::OWNER_KEY_REQUIRED));
    assert_eq!(crate::judge::owners(&v.part, &v.people).len(), 2);
}

impl HostedVault {
    /// Signs one of People's acts with `by` and folds it into People's part: the signer holds the
    /// power the kind asks, and the person it is about is no Owner.
    fn fold_people(&mut self, by: &KeyHandle, d: ActDraft) -> SignedAct {
        let act = self.sign_draft(by, d);
        let handed = core_people::Handed { power: core_people::Power::Holds, ..core_people::Handed::new(self.rooting, Moment(0)) };
        core_people::fold_act(&mut self.people, &act, &handed).expect("People's act folds");
        act
    }
}

/// The second reading's sequence: the Owner gives the Owner's role to a member who holds a key, and
/// at the same moment that key is removed. The give is judged on the keys she held as the give knew
/// them: one answer and one state, whichever of the two the fold met first. A give that had seen
/// the removal is refused, and so is the Owner's role for a person with no key and no account.
#[test]
fn t23_an_owner_is_made_of_a_key_holder_in_either_order_beside_the_keys_removal() {
    use core_people::keys::{bind_own_key, enrol_key, remove_key};
    let (mut v, member, _) = hosted_with_a_member_by_account();
    let (host, device) = (v.host, v.ks.generate());
    let key = v.ks.public(&device).expect("the key was just made");
    let possession = v.ks.sign(&device, PURPOSE_KEY_POSSESSION, &possession_message(Some(VaultId::of(&[VAULT])), member, key, KeyClass::Device)).expect("signs");
    v.fold_people(&host, enrol_key(&v.people, member, key, KeyClass::Device, Some(possession)).expect("a fresh key"));
    v.fold_people(&device, bind_own_key(&v.people, member, key).expect("her own binding"));
    // Of one moment, both written after the binding: the give and the removal.
    let at_the_binding = v.tip.clone();
    let made = v.sign_draft(&host, owners_role_to(member));
    v.tip = at_the_binding;
    let before_the_removal = v.people.clone();
    v.fold_people(&device, remove_key(&v.people, member, key).expect("her key is live"));
    // Written after the removal: the same give, and a give to a person with no key and no account.
    let other = PersonId::of(&[b"another person"]);
    let (late, keyless) = (v.sign_draft(&host, owners_role_to(member)), v.sign_draft(&host, owners_role_to(other)));
    let first_owner = proved(v.first, PeoplesProof::FirstOwnerSignIn);
    let fold_on = |people: &PeoplePart, act: &SignedAct| {
        let (history, chain, mut part) = (v.ancestry.ancestors(&act.id()), no_chain(), v.part.clone());
        let handed = Handed { people, role_table: &v.table, chain: &chain, history: &history, rooting: v.rooting };
        (fold_act_proved(&mut part, act, &first_owner, &handed).map_err(|r| r.word), part)
    };
    let (give_first, removal_first) = (fold_on(&before_the_removal, &made), fold_on(&v.people, &made));
    assert_eq!(give_first, removal_first, "one answer and one state in both orders of folding");
    assert_eq!((give_first.0, crate::judge::owners(&give_first.1, &v.people).len()), (Ok(()), 2));
    // The give that had seen the removal finds her with no key.
    assert_eq!(fold_on(&v.people, &late).0, Err(words::OWNER_KEY_REQUIRED));
    // A person with no key and no account is made no Owner.
    let mut people = v.people.clone();
    people.admit(other, PersonKind::Human);
    let (refused, part) = fold_on(&people, &keyless);
    assert_eq!((refused, &part), (Err(words::OWNER_KEY_REQUIRED), &v.part));
    // Made an Owner, she signs with that key, which is no owner key: through the fold that is
    // handed no answer of People's, her key takes no Owner's role either.
    assert_eq!(before_the_removal.key_record(&key).map(|r| r.owner_grade), Some(false));
    let firsts = crate::judge::owner_grant_of(v.first, &v.part, &v.people).expect("the first Owner's Grant");
    let by_her_key = SignedAct::sign(ActDraft::of(act_kinds::TAKE_BACK, &TakeBack { grant: firsts }).body(Some(VaultId::of(&[VAULT])), key, 99, vec![made.id()], Moment(10)), &v.ks, &device).expect("her key signs");
    let (history, chain, mut part) = (v.ancestry.ancestors(&made.id()).into_iter().chain([made.id()]).collect(), no_chain(), give_first.1.clone());
    let handed = Handed { people: &before_the_removal, role_table: &v.table, chain: &chain, history: &history, rooting: v.rooting };
    assert_eq!(fold_act_handed(&mut part, &by_her_key, &handed).map_err(|r| r.word), Err(words::OWNER_KEY_REQUIRED));
    assert_eq!(part, give_first.1);
}

/// The fold that is handed no answer of People's reads the signer alone. An act our host signs FOR
/// a member is not the first Owner's there: it names another person than the one the signer speaks
/// for, and counts for nobody.
#[test]
fn t23_our_hosts_act_made_for_a_member_is_nobodys_in_the_fold_handed_no_answer_of_peoples() {
    let (mut v, member, _) = hosted_with_a_member_by_account();
    let other = PersonId::of(&[b"another person"]);
    v.people.admit(other, PersonKind::Human);
    let hers = v.sign_for(member, owners_role_to(other));
    let before = v.part.clone();
    assert_eq!(v.fold_handed(&hers).map_err(|r| r.word), Err(words::SIGNER_UNKNOWN));
    assert_eq!(v.part, before);
}
