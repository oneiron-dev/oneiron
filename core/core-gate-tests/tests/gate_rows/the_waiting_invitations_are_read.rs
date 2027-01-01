//! `people.read_invitations`: waiting invitations are read with their public facts and never their
//! proof; closed or expired invitations (even without a tick) are not handed; and any caller
//! refused by `people.read` is refused by the same word.

use crate::laboratory::*;
use core_checkin::classes::MEMBER_ADD;
use core_checkin::{Mode, Subject, Whom};
use core_decls::grant::powers;
use core_gate::core_body::part_b::people::{
    DECLINE, INVITE, InvitationArgs, Invited, PUT_OUT, PutOutArgs, READ, READ_INVITATIONS,
    WITHDRAW, WaitingInvitation, WaitingInvitations,
};
use core_people::acts::PutOutHow;
use core_people::invitation::{InvitationState, read_invitation};
use core_people::{PersonId, PersonKind};
use core_rows::store::View;

fn has_run(haystack: &[u8], needle: &[u8], run: usize) -> bool {
    assert!(needle.len() >= run);
    needle
        .windows(run)
        .any(|w| haystack.windows(run).any(|h| h == w))
}

fn waiting(lab: &mut Lab, who: Option<&Device>) -> Vec<u8> {
    let before = (lab.rows().seq(), lab.footprint());
    let (bytes, _) = done(lab.call(who, READ_INVITATIONS, &()));
    assert_eq!((lab.rows().seq(), lab.footprint()), before);
    bytes
}

#[test]
fn two_waiting_invitations_are_read_with_their_facts_and_no_proof() {
    let mut lab = Lab::rooted();
    lab.mode(Whom::Everyone, Subject::Class(MEMBER_ADD), Mode::NeverAsk);

    let remy = lab.let_in("Remy", &[powers::INVITE, powers::READ]);

    let (mira, mira_secret) = lab.invite("Mira", PersonKind::Human);
    let sora_args = invitation("Sora", PersonKind::Agent, false, 60_000);
    let sora: Invited = lab.read(&remy, INVITE, &sora_args);

    let (mira_row, _) = read_invitation(&lab.rows(), &mira.invitation).expect("mira row");
    let (sora_row, _) = read_invitation(&lab.rows(), &sora.invitation).expect("sora row");
    let mira_proof = mira_row.proof.as_ref().expect("link invitation has proof");
    assert!(sora_row.proof.is_none());

    let bytes = waiting(&mut lab, OWNER);
    assert_eq!(waiting(&mut lab, Some(&remy)), bytes);

    let got: WaitingInvitations = decode(&bytes);
    let mut expected = vec![
        WaitingInvitation {
            id: mira_row.id,
            label: "Mira".into(),
            kind: PersonKind::Human,
            ends_at: mira_row.ends_at,
            inviter: lab.owner,
            machine: lab.machine().0,
            by_link: true,
        },
        WaitingInvitation {
            id: sora_row.id,
            label: "Sora".into(),
            kind: PersonKind::Agent,
            ends_at: sora_row.ends_at,
            inviter: remy.person,
            machine: lab.machine().0,
            by_link: false,
        },
    ];
    expected.sort_by_key(|inv| inv.id.0.to_stored());
    assert_eq!(got.invitations, expected);

    let json = serde_json::to_vec(&got).unwrap();
    let commitment = mira_proof.secret;
    assert!(!has_run(&json, commitment.to_hex().as_bytes(), 8));
    assert!(!has_run(&bytes, &commitment.to_stored(), 8));
    assert!(!has_run(&bytes, &mira_secret, 8));
    for row in [mira_row.person, sora_row.person] {
        assert!(!has_run(&bytes, &row.0.to_stored(), 16));
    }
    if let Some(admission) = &mira_proof.admission {
        assert!(!has_run(&bytes, &admission.signature.to_stored(), 8));
        assert!(!has_run(&bytes, &admission.key.to_stored(), 8));
    }
}

#[test]
fn a_withdrawn_accepted_declined_or_ended_invitation_is_not_read() {
    let mut lab = Lab::rooted();
    let reader_only = lab.let_in("ReaderOnly", &[powers::READ]);

    use InvitationState::{Accepted, Declined, Waiting, Withdrawn};

    let (withdraw, _) = lab.invite("Withdrawn", PersonKind::Human);
    let (accept, secret) = lab.invite("Accepted", PersonKind::Human);
    let direct = invitation("Declined", PersonKind::Human, false, 86_400_000);
    let decline: Invited = lab.read(OWNER, INVITE, &direct);
    let short = invitation("Ended", PersonKind::Human, true, 5_000);
    let (expired, _) = from_link(lab.read(OWNER, INVITE, &short));
    let (last, _) = lab.invite("StillWaiting", PersonKind::Agent);

    let before: WaitingInvitations = decode(&waiting(&mut lab, OWNER));
    assert_eq!(before.invitations.len(), 5);
    let invitation = before
        .invitations
        .iter()
        .find(|inv| inv.label == "Withdrawn")
        .unwrap()
        .id;
    assert_eq!(invitation, withdraw.invitation);

    let args = InvitationArgs { invitation };
    let denied = lab.call(&reader_only, WITHDRAW, &args);
    assert_eq!(refused(denied).word, core_grant::words::MISSING_POWER);
    let state = |lab: &Lab, id| read_invitation(&lab.rows(), &id).unwrap().0.state;
    assert_eq!(state(&lab, invitation), Waiting);
    lab.owner(WITHDRAW, &args);
    assert_eq!(state(&lab, invitation), Withdrawn);
    lab.join("Accepted", &accept, secret);
    assert_eq!(state(&lab, accept.invitation), Accepted);
    lab.owner(
        DECLINE,
        &InvitationArgs {
            invitation: decline.invitation,
        },
    );
    assert_eq!(state(&lab, decline.invitation), Declined);

    // Expiry is visible without a tick. Reading must leave the expired row untouched.
    lab.later(10_000);
    assert_eq!(state(&lab, expired.invitation), Waiting);
    let after: WaitingInvitations = decode(&waiting(&mut lab, OWNER));
    assert_eq!(state(&lab, expired.invitation), Waiting);
    let [only] = after.invitations.as_slice() else {
        panic!(
            "expected only the pending invitation: {:?}",
            after.invitations
        )
    };
    assert_eq!(only.id, last.invitation);
    assert_eq!(only.label, "StillWaiting");
}

#[test]
fn a_caller_people_read_refuses_is_refused_the_invitations_by_the_same_word() {
    let mut lab = Lab::rooted();
    let _ = lab.invite("Pending", PersonKind::Human);

    let no_read = lab.let_in("NoRead", &[]);

    let scoped = lab.let_in("Scoped", &[]);
    lab.give_at(scoped.holder(), &[powers::READ], world("alpha"));

    let revoked = lab.let_in("Revoked", &[]);
    let grant = lab.give(revoked.holder(), &[powers::READ]);
    lab.take_back(grant);

    let put_out = lab.let_in("PutOut", &[powers::READ]);
    lab.owner(
        PUT_OUT,
        &PutOutArgs {
            person: put_out.person,
            how: PutOutHow::Remove,
        },
    );

    let stranger = Device::new(PersonId::of(&[b"stranger"]));

    // At world("alpha"), both reads succeed for `scoped`.
    done(lab.call_at(&scoped, READ, &(), world("alpha")));
    let seen: WaitingInvitations = lab.read_at(&scoped, READ_INVITATIONS, &(), world("alpha"));
    assert_eq!(seen.invitations.len(), 1);

    let footprint_before = lab.footprint();
    let vault = core_gate::open::vault_place();
    for (caller, place) in [
        (&no_read, vault),
        (&scoped, world("beta")),
        (&revoked, vault),
        (&put_out, vault),
        (&stranger, vault),
    ] {
        let roster = refused(lab.call_at(caller, READ, &(), place));
        let invitations = refused(lab.call_at(caller, READ_INVITATIONS, &(), place));
        assert_eq!(
            invitations.word, roster.word,
            "{:?} at {place:?}",
            caller.person
        );
    }
    assert_eq!(lab.footprint(), footprint_before);
}
