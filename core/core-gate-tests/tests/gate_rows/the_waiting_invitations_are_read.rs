//! `people.read_invitations`: waiting invitations are read with their public facts and never their
//! proof; closed or expired invitations (even without a tick) are not handed; and any caller
//! refused by `people.read` is refused by the same word.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_checkin::classes::MEMBER_ADD;
use core_checkin::{Mode, Subject, Whom};
use core_decls::grant::powers;
use core_gate::call::HandedValue;
use core_gate::core_body::part_b::people::{
    DECLINE, INVITE, InvitationArgs, InviteArgs, Invited, PUT_OUT, PutOutArgs, READ,
    READ_INVITATIONS, WITHDRAW, WaitingInvitation, WaitingInvitations,
};
use core_people::acts::PutOutHow;
use core_people::invitation::{InvitationState, read_invitation};
use core_people::{PersonId, PersonKind};
use core_rows::store::View;
use laboratory::*;

fn has_run(haystack: &[u8], needle: &[u8], run: usize) -> bool {
    assert!(needle.len() >= run);
    needle
        .windows(run)
        .any(|w| haystack.windows(run).any(|h| h == w))
}

#[test]
fn two_waiting_invitations_are_read_with_their_facts_and_no_proof() {
    let mut lab = Lab::rooted();
    lab.mode(Whom::Everyone, Subject::Class(MEMBER_ADD), Mode::NeverAsk);

    // Admit a second person who can both invite and read, so the two waiting invitations have
    // distinct inviters and distinct kinds.
    let remy = lab.let_in("Remy", &[powers::INVITE, powers::READ]);

    let (mira, mira_secret) = lab.invite("Mira", PersonKind::Human);
    let sora_args = InviteArgs {
        kind: PersonKind::Agent,
        label: "Sora".into(),
        lasts: 60_000,
        by_link: false,
        asks_account: false,
    };
    let sora: Invited = lab.read(&remy, INVITE, &sora_args);

    let (mira_row, _) = read_invitation(&lab.rows(), &mira.invitation).expect("mira row");
    let (sora_row, _) = read_invitation(&lab.rows(), &sora.invitation).expect("sora row");
    let mira_proof = mira_row.proof.as_ref().expect("link invitation has proof");
    assert!(sora_row.proof.is_none());

    let seq_before = lab.rows().seq();
    let footprint_before = lab.footprint();

    let (bytes, _) = done(lab.call(OWNER, READ_INVITATIONS, &()));
    assert_eq!(lab.rows().seq(), seq_before, "read wrote no commit");
    assert_eq!(lab.footprint(), footprint_before, "read left no footprint");

    let (remy_bytes, _) = done(lab.call(&remy, READ_INVITATIONS, &()));
    assert_eq!(remy_bytes, bytes, "any roster reader gets the same list");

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

    // Neither the raw postcard answer nor its JSON form holds any run of the stored commitment,
    // link secret, co-signed admission signature, inviter key, or unaccepted person id.
    let commitment = mira_proof.secret;
    let json_bytes = serde_json::to_vec(&got).expect("JSON encodes");
    assert!(
        !has_run(&bytes, &commitment.to_stored(), 8),
        "postcard answer leaked stored commitment"
    );
    assert!(
        !has_run(&json_bytes, commitment.to_hex().as_bytes(), 8),
        "JSON answer leaked stored commitment"
    );
    assert!(
        !has_run(&bytes, &mira_secret, 8),
        "postcard answer leaked link secret"
    );
    assert!(
        !has_run(&bytes, &mira_row.person.0.to_stored(), 16),
        "postcard answer leaked invited person id"
    );
    if let Some(admission) = &mira_proof.admission {
        assert!(
            !has_run(&bytes, &admission.signature.to_stored(), 8),
            "postcard answer leaked co-signed admission signature"
        );
        assert!(
            !has_run(&bytes, &admission.key.to_stored(), 8),
            "postcard answer leaked co-signing key"
        );
    }
}

#[test]
fn a_withdrawn_accepted_declined_or_ended_invitation_is_not_read() {
    let mut lab = Lab::rooted();
    let reader_only = lab.let_in("ReaderOnly", &[powers::READ]);

    let (inv_withdraw, _) = lab.invite("Withdrawn", PersonKind::Human);
    let (inv_accept, accept_secret) = lab.invite("Accepted", PersonKind::Human);
    let inv_decline: Invited = lab.read(
        OWNER,
        INVITE,
        &InviteArgs {
            kind: PersonKind::Human,
            label: "Declined".into(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        },
    );
    let inv_ended_handed: HandedValue = lab.read(
        OWNER,
        INVITE,
        &InviteArgs {
            kind: PersonKind::Human,
            label: "Ended".into(),
            lasts: 5_000,
            by_link: true,
            asks_account: false,
        },
    );
    let inv_ended: Invited = decode(&inv_ended_handed.answer);
    let (inv_waiting, _) = lab.invite("StillWaiting", PersonKind::Agent);

    let before: WaitingInvitations = lab.read(OWNER, READ_INVITATIONS, &());
    assert_eq!(before.invitations.len(), 5);

    // Withdraw using the exact id handed by the read; withdraw's own power rule stays intact.
    let withdraw_id = before
        .invitations
        .iter()
        .find(|i| i.label == "Withdrawn")
        .expect("withdrawn candidate present before withdraw")
        .id;
    assert_eq!(withdraw_id, inv_withdraw.invitation);
    assert_eq!(
        refused(lab.call(
            &reader_only,
            WITHDRAW,
            &InvitationArgs {
                invitation: withdraw_id,
            },
        ))
        .word,
        core_grant::words::MISSING_POWER
    );
    lab.owner(
        WITHDRAW,
        &InvitationArgs {
            invitation: withdraw_id,
        },
    );
    assert_eq!(
        read_invitation(&lab.rows(), &withdraw_id)
            .expect("withdrawn row")
            .0
            .state,
        InvitationState::Withdrawn
    );

    // Accept one invitation on the invitee's own proof.
    let _accepted = lab.join("Accepted", &inv_accept, accept_secret);
    assert_eq!(
        read_invitation(&lab.rows(), &inv_accept.invitation)
            .expect("accepted row")
            .0
            .state,
        InvitationState::Accepted
    );

    // Decline one invitation.
    lab.owner(
        DECLINE,
        &InvitationArgs {
            invitation: inv_decline.invitation,
        },
    );
    assert_eq!(
        read_invitation(&lab.rows(), &inv_decline.invitation)
            .expect("declined row")
            .0
            .state,
        InvitationState::Declined
    );

    // Let the short-lived invitation pass its end by time with NO tick run.
    lab.later(10_000);
    assert_eq!(
        read_invitation(&lab.rows(), &inv_ended.invitation)
            .expect("ended row still waiting on disk")
            .0
            .state,
        InvitationState::Waiting
    );

    let seq_before = lab.rows().seq();
    let footprint_before = lab.footprint();
    let after: WaitingInvitations = lab.read(OWNER, READ_INVITATIONS, &());

    assert_eq!(
        lab.rows().seq(),
        seq_before,
        "read wrote nothing and ran nothing out"
    );
    assert_eq!(lab.footprint(), footprint_before);
    assert_eq!(
        read_invitation(&lab.rows(), &inv_ended.invitation)
            .expect("ended row untouched by read")
            .0
            .state,
        InvitationState::Waiting
    );

    assert_eq!(after.invitations.len(), 1);
    assert_eq!(after.invitations[0].id, inv_waiting.invitation);
    assert_eq!(after.invitations[0].label, "StillWaiting");
    for absent in [
        withdraw_id,
        inv_accept.invitation,
        inv_decline.invitation,
        inv_ended.invitation,
    ] {
        assert!(
            !after.invitations.iter().any(|i| i.id == absent),
            "closed or expired invitation {absent} must not be handed"
        );
    }
}

#[test]
fn a_caller_people_read_refuses_is_refused_the_invitations_by_the_same_word() {
    let mut lab = Lab::rooted();
    let _ = lab.invite("Pending", PersonKind::Human);

    // 1. In-vault person with no read Grant.
    let no_read = lab.let_in("NoRead", &[]);

    // 2. Person whose read Grant covers world("alpha") only, calling at world("beta").
    let scoped = lab.let_in("Scoped", &[]);
    lab.give_at(scoped.holder(), &[powers::READ], world("alpha"));

    // 3. Person whose read Grant was taken back.
    let revoked = lab.let_in("Revoked", &[]);
    let grant = lab.give(revoked.holder(), &[powers::READ]);
    lab.take_back(grant);

    // 4. Person who was put out.
    let put_out = lab.let_in("PutOut", &[powers::READ]);
    lab.owner(
        PUT_OUT,
        &PutOutArgs {
            person: put_out.person,
            how: PutOutHow::Remove,
        },
    );

    // 5. Unknown device key never admitted to the vault.
    let stranger = Device::new(PersonId::of(&[b"stranger"]));

    // At world("alpha"), both reads succeed for `scoped`.
    done(lab.call_at(&scoped, READ, &(), world("alpha")));
    let seen: WaitingInvitations =
        decode(&done(lab.call_at(&scoped, READ_INVITATIONS, &(), world("alpha"))).0);
    assert_eq!(seen.invitations.len(), 1);

    let footprint_before = lab.footprint();
    let cases = [
        (&no_read, core_gate::open::vault_place(), "no read grant"),
        (&scoped, world("beta"), "outside read grant place"),
        (
            &revoked,
            core_gate::open::vault_place(),
            "revoked read grant",
        ),
        (&put_out, core_gate::open::vault_place(), "put-out person"),
        (&stranger, core_gate::open::vault_place(), "unknown key"),
    ];
    for (caller, place, label) in cases {
        let roster_err = refused(lab.call_at(caller, READ, &(), place));
        let inv_err = refused(lab.call_at(caller, READ_INVITATIONS, &(), place));
        assert_eq!(
            inv_err.word, roster_err.word,
            "{label}: people.read_invitations refused with {} instead of people.read's {}",
            inv_err.word, roster_err.word
        );
    }
    assert_eq!(lab.footprint(), footprint_before);
}
