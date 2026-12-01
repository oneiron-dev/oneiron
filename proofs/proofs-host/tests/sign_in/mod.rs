//! Card T23 through the Gate, on a vault our host roots: a person proved by a sign-in alone uses the vault, and
//! an Owner's change of a risky Setting asks for the Owner's key. Each test is one sentence of the card.

use crate::example_packs::home;
use crate::{a_world, vault_place};
use core_gate::core_body::part_a::setting::{self as setting_verbs, MarkMove};
use core_gate::tables::keys::{KEEP_WHAT_WAS_SENT, RECOVERY_WAIT_MS};
use core_gate::types::ReceiptEnd;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SetBy, Value};
use pack_notes::forms::{ListArgs, NoteSeen, PutArgs, PutOutput};
use proofs_host::{Build, Vault, decode, done, refused, refused_with_receipt};

fn with_notes() -> Build {
    Build::default().with_pack(pack_notes::declaration(), pack_notes::body())
}

/// A hosted vault with the notes pack installed, and Mia, a member at `home()` who holds no key.
fn hosted_with_a_member() -> (Vault, core_people::PersonId) {
    let mut vault = Vault::open_hosted(with_notes());
    assert!(vault.host().gate().open_report().expect("the report of the open").rooted, "our host roots the vault at its first open");
    vault.install(&pack_notes::declaration());
    let mia = vault.let_in_by_account("Mia", Some(home()));
    (vault, mia)
}

#[test]
fn a_member_with_no_key_signed_in_on_the_hosted_machine_reads_and_writes_what_their_grant_gives() {
    let (mut vault, mia) = hosted_with_a_member();
    let (output, receipt) = done(vault.signed_in(mia, pack_notes::verbs::PUT, &PutArgs { text: "buy seeds".into() }, home()), &pack_notes::verbs::PUT);
    let _: PutOutput = decode(&output);
    assert_eq!((receipt.actor, receipt.end), (Holder::person(mia), ReceiptEnd::Applied), "the write is the member's own");
    assert!(!receipt.under.is_empty(), "and it runs under the Grant the Owner gave her");
    let (listed, _) = done(vault.signed_in(mia, pack_notes::verbs::LIST, &ListArgs::default(), home()), &pack_notes::verbs::LIST);
    let notes: Vec<NoteSeen> = decode(&listed);
    assert_eq!(notes.len(), 1, "she reads what she wrote");
    // Outside what her Grant gives she is refused in Grant's word, as a member with a key is.
    let elsewhere = refused(vault.signed_in(mia, pack_notes::verbs::PUT, &PutArgs { text: "elsewhere".into() }, a_world()));
    assert_eq!(elsewhere.word, core_grant::words::MISSING_POWER, "{}", elsewhere.why);
    // The same stands after a close and an open: her standing is the log's, not this process's.
    vault.reopen();
    done(vault.signed_in(mia, pack_notes::verbs::LIST, &ListArgs::default(), home()), &pack_notes::verbs::LIST);
}

#[test]
fn the_same_sign_in_on_a_vault_that_is_not_hosted_proves_nobody() {
    let mut vault = Vault::open(with_notes());
    vault.install(&pack_notes::declaration());
    let ben = vault.let_in("Ben", Some(home()));
    // No key of our host roots this vault: the Gate gives no vouch, and a made-up one proves nobody.
    let call = core_gate::types::CallId::of(&[b"a sign-in on a vault that is not hosted"]);
    let challenge = vault.host().challenge(call);
    assert!(vault.host().gate().vouch_for_sign_in(&challenge, ben.person).is_none(), "no vouch on a vault the Owner's key roots");
    let mut made_up = core_secret::Keystore::in_memory();
    let key = made_up.generate();
    let vouch = made_up.sign(&key, core_people::proof::PURPOSE_SIGN_IN_VOUCH, &challenge.sign_in_message(ben.person)).expect("the made-up key signs");
    let presented = core_people::Presented::SignIn { person: ben.person, vouch };
    let input = core_pack_api::ActInput { args: postcard::to_allocvec(&ListArgs::default()).expect("plain data"), ..Default::default() }.encode();
    let answer = vault.host().call(core_gate::types::CallReq { call, verb: pack_notes::verbs::LIST, input, presented, for_whom: None, place: home() });
    assert_eq!(refused(answer).word, core_people::words::NOT_HOSTED);
}

#[test]
fn an_owner_signed_in_with_no_key_changes_a_normal_setting() {
    let mut vault = Vault::open_hosted(Build::default());
    let (_, receipt) = done(vault.set(None, KEEP_WHAT_WAS_SENT, Value::Bool(true)), &setting_verbs::SET);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    let read: setting_verbs::ValueInForce = vault.owner(setting_verbs::READ, &KEEP_WHAT_WAS_SENT, vault_place());
    assert_eq!(read.value, Value::Bool(true), "the sign-in alone changed the normal Setting");
}

#[test]
fn the_same_owners_change_of_a_risky_setting_is_refused_with_the_word_that_asks_for_the_key() {
    let mut vault = Vault::open_hosted(Build::default());
    let (refusal, receipt) = refused_with_receipt(vault.set(None, RECOVERY_WAIT_MS, Value::Int(0)));
    assert_eq!(refusal.word, core_people::words::OWNER_KEY_ASKED, "{}", refusal.why);
    assert!(refusal.why.contains("people.sign_in_changes_risky_settings"), "the refusal names the Setting that lets it through: {}", refusal.why);
    assert_eq!(receipt.expect("a refusal after the proof leaves its receipt").end, ReceiptEnd::Refused);
    // A mark is the Owner's to move, and on a hosted vault it asks for the key as a risky value does.
    let moved = refused(vault.owner_answer(setting_verbs::MOVE_MARK, &MarkMove { key: KEEP_WHAT_WAS_SENT, to: SetBy::Risky }, vault_place()));
    assert_eq!(moved.word, core_people::words::OWNER_KEY_ASKED, "{}", moved.why);
    // The Setting that would let the sign-in through is risky itself: it takes the key once.
    let switch = refused(vault.set(None, Name::new("people.sign_in_changes_risky_settings"), Value::Bool(true)));
    assert_eq!(switch.word, core_people::words::OWNER_KEY_ASKED, "{}", switch.why);
    let read: setting_verbs::ValueInForce = vault.owner(setting_verbs::READ, &RECOVERY_WAIT_MS, vault_place());
    assert_eq!(read.value, Value::Int(core_gate::tables::RECOVERY_WAIT_DEFAULT_MS), "nothing changed");
}
