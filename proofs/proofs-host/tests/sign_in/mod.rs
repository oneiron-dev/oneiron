//! Card T23 through the Gate, on a vault our host roots: a person proved by a sign-in alone uses the vault, and
//! an Owner's change of a risky Setting asks for the Owner's key. Each test is one sentence of the card.

use crate::example_packs::home;
use crate::{a_world, vault_place};
use core_gate::core_body::part_a::setting::{self as setting_verbs, MarkMove, SlotValue};
use core_gate::core_body::part_b::people as people_verbs;
use core_grant::Reach;
use core_people::HowProved;
use core_setting::SettingPlace;
use core_gate::tables::keys::{KEEP_WHAT_WAS_SENT, RECOVERY_WAIT_MS};
use core_gate::types::ReceiptEnd;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SetBy, Value};
use proofs_test_client::forms::{ListArgs, NoteSeen, PutArgs, PutOutput};
use proofs_host::{Build, Vault, decode, done, refused, refused_with_receipt};

fn with_notes() -> Build {
    Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body())
}

/// A hosted vault with the notes pack installed, and Mia, a member at `home()` who holds no key.
fn hosted_with_a_member() -> (Vault, core_people::PersonId) {
    let mut vault = Vault::open_hosted(with_notes());
    assert!(vault.host().gate().open_report().expect("the report of the open").rooted, "our host roots the vault at its first open");
    vault.install(&proofs_test_client::declaration());
    let mia = vault.let_in_by_account("Mia", Some(home()));
    (vault, mia)
}

#[test]
fn a_member_put_out_is_nobody_from_the_put_outs_moment_on() {
    let (mut vault, mia) = hosted_with_a_member();
    done(vault.signed_in(mia, proofs_test_client::verbs::PUT, &PutArgs { text: "before".into() }, home()), &proofs_test_client::verbs::PUT);
    let put_out = vault.owner_answer(people_verbs::PUT_OUT, &people_verbs::PutOutArgs { person: mia, how: core_people::acts::PutOutHow::Remove }, vault_place());
    vault.done_or_confirmed(put_out, &people_verbs::PUT_OUT);
    let after = refused(vault.signed_in(mia, proofs_test_client::verbs::LIST, &ListArgs::default(), home()));
    assert_eq!(after.word, core_people::words::PERSON_NOT_IN, "her sign-in proves nobody: {}", after.why);
    vault.reopen();
    let reopened = refused(vault.signed_in(mia, proofs_test_client::verbs::LIST, &ListArgs::default(), home()));
    assert_eq!(reopened.word, core_people::words::PERSON_NOT_IN, "and nobody after a close and an open");
}

/// Join line D16 through the base host: our host's vouch names the account. A sign-in to ANOTHER account at the
/// same machine, vouched for the same person, proves nobody; nor does an invitee's accept whose arguments name
/// another account than the one our host vouched for (the accept binds the account the vouch signed, and no other).
#[test]
fn a_sign_in_to_another_account_at_the_same_machine_vouched_for_the_same_person_proves_nobody() {
    let (mut vault, mia) = hosted_with_a_member();
    let (hers, another) = (proofs_host::host_account("Mia"), proofs_host::host_account("another account of this machine"));
    done(vault.signed_in_to(hers, mia, proofs_test_client::verbs::LIST, &ListArgs::default(), home()), &proofs_test_client::verbs::LIST);
    let refusal = refused(vault.signed_in_to(another, mia, proofs_test_client::verbs::LIST, &ListArgs::default(), home()));
    assert_eq!(refusal.word, core_people::words::OTHER_ACCOUNT, "{}", refusal.why);

    let (invited, secret) = vault.invite_asking_account("Noa");
    let noas = proofs_host::host_account("Noa");
    let swapped = refused(vault.accept_signed_in(invited.invitation, secret, invited.person, noas, another));
    assert_eq!(swapped.word, core_people::words::BAD_PROOF, "an accept that names another account than the vouch: {}", swapped.why);
    // A member's vouch is not an invitee's: the accept is proved by the vouch made for this invitation alone.
    let as_a_member = refused(vault.signed_in_to(noas, invited.person, people_verbs::ACCEPT_INVITE, &people_verbs::AcceptArgs { invitation: invited.invitation, secret, with: people_verbs::AcceptWith::Account { subject: noas } }, vault_place()));
    assert_eq!(as_a_member.word, core_people::words::PERSON_NOT_IN, "{}", as_a_member.why);
    done(vault.accept_signed_in(invited.invitation, secret, invited.person, noas, noas), &people_verbs::ACCEPT_INVITE);
}
