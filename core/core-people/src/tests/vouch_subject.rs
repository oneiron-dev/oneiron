//! Tests of the two things People owes the join of card T23: our host's vouch for a sign-in names
//! the account's subject (join line D16), and an invitee who holds no key accepts on our host's
//! vouch. Each proves a promise or a door.

use super::sign_in::{SECRET, account_accept, challenge_here, hosted_with_account_invitation, presented, subject};
use super::*;
use crate::invitee::*;

/// Our host's vouch that `person`, the invitee of `id`, signed in to `account`, for `ch`.
fn invitee_vouch(v: &Vault, host: &KeyHandle, ch: &Challenge, id: InvitationId, person: PersonId, account: &str) -> Signature {
    v.w.ks.sign(host, PURPOSE_INVITEE_SIGN_IN_VOUCH, &invitee_sign_in_message(ch, &id, person, &subject(account))).unwrap()
}

fn invitee_of(v: &Vault, id: &InvitationId) -> PersonId {
    read_invitation(&v.store.snapshot(), id).unwrap().0.person
}

#[test]
fn d16_a_sign_in_to_another_account_of_the_same_machine_proves_no_member_whose_record_binds_one() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, _) = v.accept_with_account(&hh, id, &here).unwrap();
    let ch = challenge(40);
    // The same person, two accounts of the same machine, each vouched for by our host.
    let bound = prove(&v.part, &v.rooting, &ch, &v.w.sign_in_to(&hh, member, subject("member"), &ch)).unwrap();
    assert_eq!((bound.person, bound.kind, bound.owner_grade), (member, ProofKind::SignIn, false));
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &v.w.sign_in_to(&hh, member, subject("another"), &ch))), words::OTHER_ACCOUNT);
    // A vouch that names no account proves nobody whose record binds one.
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, member, &ch))), words::OTHER_ACCOUNT);
    // The vouch covers the subject: one made for the other account, presented with the bound one, does not verify.
    let Presented::Account { vouch, .. } = v.w.sign_in_to(&hh, member, subject("another"), &ch) else { unreachable!() };
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &Presented::Account { person: member, subject: subject("member"), vouch })), words::BAD_PROOF);
}

/// An OPEN DOOR, not a promise: the compare of D16 is skipped for the first Owner, whose record
/// binds no account. This test holds the door as it stands, so that closing it (start B binding
/// the first Owner's account) changes this test and not a silent behaviour.
#[test]
fn d16_open_door_any_account_of_the_machine_or_none_proves_the_first_owner_whose_record_binds_none() {
    let (v, hh, _) = hosted_with_account_invitation();
    let ch = challenge(40);
    for presented in [v.w.sign_in(&hh, v.first, &ch), v.w.sign_in_to(&hh, v.first, subject("owner"), &ch), v.w.sign_in_to(&hh, v.first, subject("any other"), &ch)] {
        let proved = prove(&v.part, &v.rooting, &ch, &presented).unwrap();
        assert_eq!((proved.person, proved.owner_grade), (v.first, true));
    }
}

#[test]
fn t23_an_invitee_with_our_hosts_vouch_accepts_once_and_is_in_with_the_account_bound() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let (invitee, ch, here) = (invitee_of(&v, &id), challenge_here(&v), v.signed_in_here());
    let vouch = invitee_vouch(&v, &hh, &ch, id, invitee, "member");
    let proved = prove_invitee_by_vouch(&v.store.snapshot(), &v.rooting, &ch, &presented(id, "member"), invitee, &vouch).unwrap();
    assert_eq!((proved.person, proved.invitation, proved.subject), (invitee, id, subject("member")));
    // The machine signs the accept for the invitee; it lands as rows and in the fold.
    let draft = account_accept_draft(&v.store.snapshot(), &proved, SECRET).unwrap();
    v.w.actor = Some(invitee);
    let act = v.w.sign(&hh, draft, 20);
    v.w.actor = None;
    let accepted = accept_by_account(&v.store.snapshot(), &proved, Some(act.clone()), machine("here"), Moment(20), place()).unwrap();
    fold_act(&mut v.part, &act, &here).unwrap();
    apply(&mut v.wh, accepted.batch).unwrap();
    assert!(v.part.is_in(&invitee) && v.part.keys_of(&invitee).is_empty());
    assert_eq!(v.part.account_of(&invitee), Some(&AccountBound { machine: machine("here"), subject: subject("member"), by: Some(act.id()) }));
    // In, she is proved by a sign-in to that account.
    let later = challenge(40);
    assert_eq!(prove(&v.part, &v.rooting, &later, &v.w.sign_in_to(&hh, invitee, subject("member"), &later)).unwrap().person, invitee);
    // The same accept told again lands nothing: the proof, the rows and the fold each refuse it.
    let before = v.part.clone();
    assert_eq!(word(prove_invitee_by_vouch(&v.store.snapshot(), &v.rooting, &ch, &presented(id, "member"), invitee, &vouch)), words::INVITATION_CLOSED);
    assert_eq!(word(accept_by_account(&v.store.snapshot(), &proved, Some(act.clone()), machine("here"), Moment(20), place())), words::INVITATION_CLOSED);
    assert_eq!(word(fold_act(&mut v.part, &act, &here)), words::INVITATION_CLOSED);
    assert_eq!(v.part, before);
}

#[test]
fn t23_a_vouch_for_another_person_invitation_account_or_vault_proves_no_invitee() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let other = v.invite_asking_account(&hh, ProofAsked::Account);
    let (invitee, ch, first) = (invitee_of(&v, &id), challenge_here(&v), v.first);
    let prove_with = |v: &Vault, person: PersonId, vouch: &Signature| word(prove_invitee_by_vouch(&v.store.snapshot(), &v.rooting, &ch, &presented(id, "member"), person, vouch));
    // Another person: a vouch for them does not verify for the invitee, and for themselves they are not the one invited.
    let for_first = invitee_vouch(&v, &hh, &ch, id, first, "member");
    assert_eq!(prove_with(&v, invitee, &for_first), words::BAD_PROOF);
    assert_eq!(prove_with(&v, first, &for_first), words::NOT_THE_INVITEE);
    // Another invitation, another account, another vault's challenge.
    assert_eq!(prove_with(&v, invitee, &invitee_vouch(&v, &hh, &ch, other, invitee, "member")), words::BAD_PROOF);
    assert_eq!(prove_with(&v, invitee, &invitee_vouch(&v, &hh, &ch, id, invitee, "another")), words::BAD_PROOF);
    let elsewhere = Challenge { vault: Some(VaultId::of(&[b"another vault"])), ..ch.clone() };
    assert_eq!(prove_with(&v, invitee, &invitee_vouch(&v, &hh, &elsewhere, id, invitee, "member")), words::BAD_PROOF);
    // A member's vouch is not an invitee's, nor an invitee's a member's.
    let Presented::Account { vouch: members, .. } = v.w.sign_in_to(&hh, invitee, subject("member"), &ch) else { unreachable!() };
    assert_eq!(prove_with(&v, invitee, &members), words::BAD_PROOF);
    let invitees = invitee_vouch(&v, &hh, &ch, id, invitee, "member");
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &Presented::Account { person: invitee, subject: subject("member"), vouch: invitees.clone() })), words::BAD_PROOF);
    // The secret is still asked for, and the right vouch proves her.
    let wrong_secret = PresentedAccount { secret: [7; 32], ..presented(id, "member") };
    assert_eq!(word(prove_invitee_by_vouch(&v.store.snapshot(), &v.rooting, &ch, &wrong_secret, invitee, &invitees)), words::INVITATION_SECRET_WRONG);
    assert!(prove_invitee_by_vouch(&v.store.snapshot(), &v.rooting, &ch, &presented(id, "member"), invitee, &invitees).is_ok());
}

#[test]
fn t23_a_vouch_on_a_vault_that_is_not_hosted_proves_no_invitee() {
    let (v, hh, id) = hosted_with_account_invitation();
    let (invitee, ch) = (invitee_of(&v, &id), challenge_here(&v));
    let vouch = invitee_vouch(&v, &hh, &ch, id, invitee, "member");
    // The same key, rooting the vault as the Owner's own, or no root at all: its vouch proves nobody.
    let own = Rooting::SelfHosted { root: v.w.ks.public(&hh).unwrap() };
    for rooting in [own, Rooting::None] {
        assert_eq!(word(prove_invitee_by_vouch(&v.store.snapshot(), &rooting, &ch, &presented(id, "member"), invitee, &vouch)), words::NOT_HOSTED);
    }
}

/// The door: a decode site left on the other form refuses, and never reads a land step as a
/// prepare step with the signed accept dropped (the reader of a verb's input ignores bytes left over).
#[test]
fn t23_the_bytes_of_each_form_of_the_accepts_arguments_refuse_as_the_other() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let (draft, proved) = account_accept(&v, id);
    v.w.actor = Some(proved.person);
    let act = v.w.sign(&hh, draft, 20);
    for signed in [None, Some(act)] {
        let old = postcard::to_allocvec(&AcceptInviteArgs { invitation: id, secret: SECRET, class: KeyClass::Device, signed: signed.clone() }).unwrap();
        assert!(postcard::from_bytes::<AcceptInviteArgs>(&old).is_ok());
        assert!(postcard::from_bytes::<AcceptArgs>(&old).is_err(), "the old form read as the new one");
        for with in [AcceptWith::Key { class: KeyClass::Device, signed: signed.clone() }, AcceptWith::Account { subject: subject("member") }] {
            let args = AcceptArgs { with, invitation: id, secret: SECRET };
            let new = postcard::to_allocvec(&args).unwrap();
            assert_eq!(postcard::from_bytes::<AcceptArgs>(&new).unwrap(), args);
            assert!(postcard::from_bytes::<AcceptInviteArgs>(&new).is_err(), "the new form read as the old one");
        }
    }
}
