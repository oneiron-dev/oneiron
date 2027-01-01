use crate::example_packs::home;
use crate::vault_place;
use core_gate::core_body::part_b::people::{ACCEPT_INVITE, AcceptArgs, AcceptWith};
use core_people::words::{BAD_PROOF, OTHER_ACCOUNT, PERSON_NOT_IN};
use proofs_host::{Build, Vault, done, host_account, refused};
use proofs_test_client::forms::{ListArgs, PutArgs};
use proofs_test_client::verbs::{LIST, PUT};

fn hosted_with_a_member() -> (Vault, core_people::PersonId) {
    let notes = proofs_test_client::declaration();
    let mut vault =
        Vault::open_hosted(Build::default().with_pack(notes.clone(), proofs_test_client::body()));
    assert!(
        vault
            .host()
            .gate()
            .open_report()
            .expect("open report")
            .rooted
    );
    vault.install(&notes);
    let mia = vault.let_in_by_account("Mia", Some(home()));
    (vault, mia)
}

#[test]
fn a_member_put_out_is_nobody_from_the_put_outs_moment_on() {
    let (mut vault, mia) = hosted_with_a_member();
    let note = PutArgs {
        text: "before".into(),
    };
    done(vault.signed_in(mia, PUT, &note, home()), &PUT);
    vault.remove_person(mia);
    let denied = |vault: &mut Vault| {
        let refusal = refused(vault.signed_in(mia, LIST, &ListArgs::default(), home()));
        assert_eq!(refusal.word, PERSON_NOT_IN, "{}", refusal.why);
    };
    denied(&mut vault);
    vault.reopen();
    denied(&mut vault);
}

#[test]
fn a_sign_in_to_another_account_at_the_same_machine_vouched_for_the_same_person_proves_nobody() {
    let (mut vault, mia) = hosted_with_a_member();
    let (hers, another) = (
        host_account("Mia"),
        host_account("another account of this machine"),
    );
    let list = ListArgs::default();
    done(vault.signed_in_to(hers, mia, LIST, &list, home()), &LIST);
    assert_eq!(
        refused(vault.signed_in_to(another, mia, LIST, &list, home())).word,
        OTHER_ACCOUNT
    );

    let (invited, secret) = vault.invite_asking_account("Noa");
    let noas = host_account("Noa");
    let accept = |vault: &mut Vault, named| {
        vault.accept_signed_in(invited.invitation, secret, invited.person, noas, named)
    };
    assert_eq!(refused(accept(&mut vault, another)).word, BAD_PROOF);

    // An invitation needs its own proof, even when the named account matches.
    let args = AcceptArgs {
        invitation: invited.invitation,
        secret,
        with: AcceptWith::Account { subject: noas },
    };
    let signed = vault.signed_in_to(noas, invited.person, ACCEPT_INVITE, &args, vault_place());
    assert_eq!(refused(signed).word, PERSON_NOT_IN);
    done(accept(&mut vault, noas), &ACCEPT_INVITE);
}
