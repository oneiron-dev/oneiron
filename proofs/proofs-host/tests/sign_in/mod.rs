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
fn a_member_with_no_key_signed_in_on_the_hosted_machine_reads_and_writes_what_their_grant_gives() {
    let (mut vault, mia) = hosted_with_a_member();
    let (output, receipt) = done(vault.signed_in(mia, proofs_test_client::verbs::PUT, &PutArgs { text: "buy seeds".into() }, home()), &proofs_test_client::verbs::PUT);
    let _: PutOutput = decode(&output);
    assert_eq!((receipt.actor, receipt.end), (Holder::person(mia), ReceiptEnd::Applied), "the write is the member's own");
    assert!(!receipt.under.is_empty(), "and it runs under the Grant the Owner gave her");
    assert_eq!(receipt.proved.as_deref(), Some(HowProved::MachineWord.says()), "the receipt says she was proved by the machine's word, never by a key");
    let (listed, _) = done(vault.signed_in(mia, proofs_test_client::verbs::LIST, &ListArgs::default(), home()), &proofs_test_client::verbs::LIST);
    let notes: Vec<NoteSeen> = decode(&listed);
    assert_eq!(notes.len(), 1, "she reads what she wrote");
    // Outside what her Grant gives she is refused in Grant's word, as a member with a key is.
    let elsewhere = refused(vault.signed_in(mia, proofs_test_client::verbs::PUT, &PutArgs { text: "elsewhere".into() }, a_world()));
    assert_eq!(elsewhere.word, core_grant::words::MISSING_POWER, "{}", elsewhere.why);
    // A SIGNED act of hers (a normal Setting, under the power the Owner gave her by name): this machine's key signs
    // it and names her as its actor, and the fold counts it as hers on the log.
    vault.give(Holder::person(mia), None, &[setting_verbs::SET], Reach::Vault);
    let keep = SlotValue { key: KEEP_WHAT_WAS_SENT, place: SettingPlace::Vault, value: Value::Bool(true) };
    // A member's change asks first: the Owner's yes lets it run, and it is signed when it runs.
    let asked = vault.signed_in(mia, setting_verbs::SET, &keep, vault_place());
    vault.done_or_confirmed(asked, &setting_verbs::SET);
    let read: setting_verbs::ValueInForce = vault.owner(setting_verbs::READ, &KEEP_WHAT_WAS_SENT, vault_place());
    assert_eq!(read.value, Value::Bool(true), "the act the machine signed for her counts");
    // The same stands after a close and an open: her standing is the log's, not this process's.
    vault.reopen();
    done(vault.signed_in(mia, proofs_test_client::verbs::LIST, &ListArgs::default(), home()), &proofs_test_client::verbs::LIST);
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

#[test]
fn the_same_sign_in_on_a_vault_that_is_not_hosted_proves_nobody() {
    let mut vault = Vault::open(with_notes());
    vault.install(&proofs_test_client::declaration());
    let ben = vault.let_in("Ben", Some(home()));
    // No key of our host roots this vault: the Gate gives no vouch, and a made-up one proves nobody.
    let call = core_gate::types::CallId::of(&[b"a sign-in on a vault that is not hosted"]);
    let challenge = vault.host().challenge(call);
    assert!(vault.host().gate().vouch_for_sign_in(&challenge, ben.person, proofs_host::host_account("Ben")).is_none(), "no vouch on a vault the Owner's key roots");
    let mut made_up = core_secret::Keystore::in_memory();
    let key = made_up.generate();
    let vouch = made_up.sign(&key, core_people::proof::PURPOSE_SIGN_IN_VOUCH, &challenge.sign_in_message(ben.person)).expect("the made-up key signs");
    let presented = core_people::Presented::SignIn { person: ben.person, vouch };
    let input = core_pack_api::ActInput { args: postcard::to_allocvec(&ListArgs::default()).expect("plain data"), ..Default::default() }.encode();
    let answer = vault.host().call(core_gate::types::CallReq { call, verb: proofs_test_client::verbs::LIST, input, presented, for_whom: None, place: home() });
    assert_eq!(refused(answer).word, core_people::words::NOT_HOSTED);
    // The key on his device proves him there, and the receipt says so.
    let (_, receipt) = done(vault.call_as(&ben.key, proofs_test_client::verbs::LIST, &ListArgs::default(), home()), &proofs_test_client::verbs::LIST);
    assert_eq!(receipt.proved.as_deref(), Some(HowProved::OwnKey.says()));
}

#[test]
fn an_owner_signed_in_with_no_key_changes_a_normal_setting() {
    let mut vault = Vault::open_hosted(Build::default());
    let (_, receipt) = done(vault.set(None, KEEP_WHAT_WAS_SENT, Value::Bool(true)), &setting_verbs::SET);
    assert_eq!((receipt.end, receipt.proved.as_deref()), (ReceiptEnd::Applied, Some(HowProved::MachineWord.says())), "the receipt says how the Owner was proved");
    let read: setting_verbs::ValueInForce = vault.owner(setting_verbs::READ, &KEEP_WHAT_WAS_SENT, vault_place());
    assert_eq!(read.value, Value::Bool(true), "the sign-in alone changed the normal Setting");
}

#[test]
fn the_same_owners_change_of_a_risky_setting_is_refused_with_the_word_that_asks_for_the_key() {
    let mut vault = Vault::open_hosted(Build::default());
    // Card T23-FIRST-KEY: this Owner holds no key, so the word asks for a fresh login (the sudo mode) or a passkey.
    let (refusal, receipt) = refused_with_receipt(vault.set(None, RECOVERY_WAIT_MS, Value::Int(0)));
    assert_eq!(refusal.word, core_checkin::words::SUDO_LAPSED, "{}", refusal.why);
    assert!(refusal.why.contains("people.sign_in_changes_risky_settings"), "the refusal names the Setting that lets it through: {}", refusal.why);
    let receipt = receipt.expect("a refusal after the proof leaves its receipt");
    assert_eq!((receipt.end, receipt.proved.as_deref()), (ReceiptEnd::Refused, Some(HowProved::MachineWord.says())), "the refusal's receipt says he was proved by a sign-in");
    // A mark is the Owner's to move, and on a hosted vault it asks for the key as a risky value does.
    let moved = refused(vault.owner_answer(setting_verbs::MOVE_MARK, &MarkMove { key: KEEP_WHAT_WAS_SENT, to: SetBy::Risky }, vault_place()));
    assert_eq!(moved.word, core_checkin::words::SUDO_LAPSED, "{}", moved.why);
    // The Setting that would let the sign-in through is risky itself: it takes the key once.
    let switch = refused(vault.set(None, Name::new("people.sign_in_changes_risky_settings"), Value::Bool(true)));
    assert_eq!(switch.word, core_checkin::words::SUDO_LAPSED, "{}", switch.why);
    let read: setting_verbs::ValueInForce = vault.owner(setting_verbs::READ, &RECOVERY_WAIT_MS, vault_place());
    assert_eq!(read.value, Value::Int(core_gate::tables::RECOVERY_WAIT_DEFAULT_MS), "nothing changed");
}

/// The second reading's door: card T23 is asked of a body's call as of the person's own. A value AT A ROW is a
/// stored row and never a signed act, so no fold judges it afterwards. A pack that holds the Owner's Grant naming
/// the risky key changes it inside the call of an Owner who only signed in: refused with the word that asks for
/// the key, as the Owner's own call is.
#[test]
fn a_packs_change_of_a_risky_setting_at_a_row_inside_the_call_of_an_owner_who_only_signed_in_asks_for_the_key() {
    use crate::example_packs::library::{self, BareArgs, KEY_LOAN_DAYS, LOAN_DAYS_DEFAULT, kinds, verbs};
    use core_pack_api::decls::grant::{pack_holder, powers};
    use core_pack_api::rows::store::RowKey;
    use proofs_host::calling_pack::{self, Called, calling};
    use setting_verbs::{RowSlot, RowSlotValue, SET, SET_AT_ROW};
    let (library, library_body) = library::with_a_risky_key();
    let (caller, caller_body) = calling(SET_AT_ROW);
    let mut vault = Vault::open_hosted(Build::default().with_pack(library.clone(), library_body).with_pack(caller.clone(), caller_body));
    vault.install(&library);
    vault.install(&caller);
    // The pack holds the power to set, the read that shows it the shelf, and the Owner's Grant that names the key:
    // only the way its first caller was proved stands between it and the change.
    let names_the_key = core_grant::setting_key_power(&KEY_LOAN_DAYS).expect("a key's power");
    vault.give(pack_holder(&calling_pack::PACK), None, &[SET, powers::READ, names_the_key], Reach::Vault);
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: b"north".to_vec(), note: "the north shelf".into() }, home());
    let five_days = RowSlotValue { at: RowSlot { key: KEY_LOAN_DAYS, kind: kinds::SHELF, row: RowKey::new(kinds::SHELF, b"north".to_vec()), person: None }, value: Value::Int(5) };

    let own = refused(vault.owner_answer(SET_AT_ROW, &five_days, home()));
    assert_eq!(own.word, core_checkin::words::SUDO_LAPSED, "the Owner's own call (card T23-FIRST-KEY: no key, so a fresh login): {}", own.why);
    let called: Called = vault.owner(calling_pack::CALL, &five_days, home());
    assert_eq!(called.refused.as_deref(), Some(core_people::words::OWNER_KEY_ASKED.as_str()), "the pack's call inside the Owner's: {called:?}");
    let days: i64 = vault.owner(verbs::LOAN_DAYS, &b"north".to_vec(), home());
    assert_eq!(days, LOAN_DAYS_DEFAULT, "nothing changed at the shelf");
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
