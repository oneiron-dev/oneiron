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
