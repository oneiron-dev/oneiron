//! Each helper of the crate, used once on the core alone: what a pack's test leans on holds before a pack is there.

mod access_ends;
mod default_end;
mod asked_by_packs;
mod erase_wait;
mod example_packs;
mod grant_pause;
mod owner_reach;
mod project_on_a_second_machine;
mod person_let_back_in;
mod renewal;
mod roster_read;
mod second_reading;
mod sign_in;
mod sudo_mode;

use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::rows::scope::Place;
use core_people::{PersonId, PersonKind};
use proofs_host::calling_pack::{self, Called, calling};
use core_gate::core_body::part_a::memory::SearchQuery;
use core_gate::core_body::part_b::secret::{self as secret_verbs, PutArgs, PutDone, UseArgs};
use core_secret::broker::{Binding, Destination, OutsideRequest, Placement};
use core_pack_api::rows::memory::TABLE_RECORD;
use proofs_host::{Answer, Authority, Build, Route, Service, Vault, done, holds, refused};

fn vault_place() -> Place {
    core_vault::log::log_place()
}

fn a_world() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.host_test"), &[b"a world"]))
}

fn people(vault: &mut Vault) -> Vec<(PersonId, PersonKind)> {
    vault.owner(Name::new("people.read"), &(), vault_place())
}

/// The door of the set-up: the vault a test gets is rooted, its Owner is answered, a member let in the real way is
/// in and is proved by the key on their device, the scan reads the stored rows, and after a close, a reopen and a
/// tick the vault answers the same.
#[test]
fn a_rooted_vault_answers_its_owner_and_a_member_and_stands_after_a_reopen() {
    let mut vault = Vault::open(Build::default());
    let report = vault.host().gate().open_report().expect("the report of the open");
    assert!(report.rooted && report.vault.is_some(), "the vault of a test is rooted");
    assert_eq!(people(&mut vault).len(), 1, "the first person");
    let ben = vault.let_in("Ben", Some(a_world()));
    let before = people(&mut vault);
    assert!(before.iter().any(|(person, _)| *person == ben.person), "the member is in: {before:?}");
    let own = vault.call_as(&ben.key, Name::new("checkin.open_asks"), &(), vault_place());
    assert!(!matches!(&own, CallAnswer::Refused { refusal, .. } if refusal.word == core_people::words::BAD_PROOF), "the member's key proves their call: {own:?}");
    assert!(!vault.tables_holding(b"Ben").is_empty(), "the scan reads the rows: one holds the member's label");
    assert!(vault.tables_holding(b"no row holds these words").is_empty());
    vault.reopen();
    assert!(vault.tick_after(100).refused.is_empty());
    assert_eq!(people(&mut vault), before, "the same answer after the close and the open");
}

/// The door of the second machine: a machine paired the real way holds the vault, and a call its own host proves
/// with the machine's key reaches the Gate as that machine's (the receipt names the machine as its actor).
#[test]
fn a_second_paired_machine_holds_the_vault_and_calls_as_itself() {
    let mut vault = Vault::open(Build::default());
    let mut second = vault.pair_a_second_machine();
    let (first, paired) = (vault.this_machine(), second.this_machine());
    assert_ne!(first, paired);
    let answer = second.as_this_machine(Name::new("people.read"), &(), vault_place());
    let receipt = match answer {
        CallAnswer::Done { receipt, .. } | CallAnswer::Held { receipt, .. } => receipt,
        CallAnswer::Refused { receipt, refusal } => receipt.unwrap_or_else(|| panic!("the machine is proved before its call is judged: {refusal}")),
    };
    assert_eq!(receipt.actor, paired, "the call is the paired machine's");
    // A person's device is no machine of the vault: a person let in on the first machine calls the second one
    // with the same key, and is proved there once the copies rest.
    let ben = vault.let_in("Ben", None);
    vault.exchange_with(&mut second);
    let answer = second.call_as(&ben.key, Name::new("people.read"), &(), vault_place());
    let receipt = match answer {
        CallAnswer::Done { receipt, .. } | CallAnswer::Held { receipt, .. } => receipt,
        CallAnswer::Refused { receipt, refusal } => receipt.unwrap_or_else(|| panic!("the person is proved on the second machine before the call is judged: {refusal}")),
    };
    assert_eq!(receipt.actor, Holder::person(ben.person), "the call on the second machine is the person's");
}

/// A FAILING SENTENCE of the core, kept for the builder who mends it: a member's Grant is in force on a paired
/// machine once the copies rest. Today the member is proved there and their call is refused for a missing power
/// (`grant.missing_power`) until the paired machine is closed and opened once: the test passes with a
/// `second.reopen()` before the call.
#[test]
#[ignore = "GAP core-gate open: a copy that joined writes the defaults of its build only at its next open, so until then a person's Grant by a role is not in force on the paired machine"]
fn a_members_grant_is_in_force_on_a_paired_machine_once_the_copies_rest() {
    let mut vault = Vault::open(Build::default());
    let mut second = vault.pair_a_second_machine();
    let ben = vault.let_in("Ben", Some(a_world()));
    vault.exchange_with(&mut second);
    let search = SearchQuery { words: Some("seeds".into()), vector: None, tables: vec![TABLE_RECORD], limit: 0 };
    let (_, receipt) = done(second.call_as(&ben.key, Name::new("memory.search"), &search, a_world()), &Name::new("memory.search"));
    assert_eq!(receipt.actor, Holder::person(ben.person), "the call on the second machine is the member's");
    assert!(!receipt.under.is_empty(), "and it runs under their Grant");
}

/// The door of the calling pack: installed with no step by hand, its job fires at the install's tick as the pack
/// and calls the verb it was given THROUGH THE GATE, which judges the call like any other: the pack's own Grant
/// holds no power to read People, so the call is refused with Grant's word, and the pack keeps that answer.
#[test]
fn the_calling_packs_job_calls_the_verb_it_was_given_as_the_pack() {
    let (declaration, body) = calling(Name::new("people.read"));
    let mut vault = Vault::open(Build::default().with_pack(declaration.clone(), body));
    let mut receipts = vault.install(&declaration).receipts;
    receipts.extend(vault.ticks(4));
    let fired = receipts.iter().find(|r| r.verb == calling_pack::CALL && r.actor.kind == HolderKind::Pack).unwrap_or_else(|| panic!("the job fired as the pack: {receipts:?}"));
    assert_eq!(fired.end, ReceiptEnd::Applied);
    let called: Vec<Called> = vault.rows_of(&calling_pack::TABLE_CALLED);
    let [called] = called.as_slice() else { panic!("one firing, one row: {called:?}") };
    assert_eq!((called.verb.clone(), called.done.clone(), called.refused.as_deref()), (Name::new("people.read"), None, Some("grant.missing_power")));
}

/// The Owner keeps a made-up login for "mail.example" and uses it once: `POST /send` leaves as an intent.
fn keep_and_use_a_login_once(vault: &mut Vault) {
    let binding = Binding { account: Id::of(Purpose::new("proofs.host_test"), &[b"an account"]), destination: Destination { host: "mail.example".into(), subdomains: false }, purpose: secret_verbs::USE };
    let put = PutArgs { bindings: vec![binding.clone()], placement: Placement::BearerHeader, paid: false, value: b"stand-in-token-0001".to_vec() };
    let kept: PutDone = vault.owner(secret_verbs::PUT, &put, vault_place());
    let request = OutsideRequest { host: "mail.example".into(), method: "POST".into(), path: "/send".into() };
    done(vault.owner_answer(secret_verbs::USE, &UseArgs { secret: kept.secret, binding, request }, vault_place()), &secret_verbs::USE);
}

/// The Owner's export with his kept values (the batch read's F14): by his own key and unasked, the archive comes
/// with the values sealed beside it, no file holds a value in the open, the reveal is counted on the record, and a
/// restore on a new machine keeps the value again under the id it had.
#[test]
fn the_owners_export_with_kept_values_carries_them_sealed_and_a_restore_keeps_them_again() {
    const VALUE: &str = "stand-in-token-0001";
    let mut vault = Vault::open(Build::default());
    let binding = Binding { account: Id::of(Purpose::new("proofs.host_test"), &[b"an account"]), destination: Destination { host: "mail.example".into(), subdomains: false }, purpose: secret_verbs::USE };
    let put = PutArgs { bindings: vec![binding], placement: Placement::BearerHeader, paid: false, value: VALUE.as_bytes().to_vec() };
    let kept: PutDone = vault.owner(secret_verbs::PUT, &put, vault_place());
    let custody_of = |vault: &mut Vault| -> Vec<core_secret::CustodyRecord> {
        let rows = vault.stored_rows();
        vault.reopen();
        rows.into_iter().filter(|(key, _)| key.table == core_secret::custody::TABLE_CUSTODY).filter_map(|(_, row)| secret_verbs::custody_record_of(&row)).collect()
    };
    let reveals_before = custody_of(&mut vault)[0].reveals;

    let files = vault.archive_with_kept_values();
    assert_eq!(files.get("secrets.key").map(|key| key.len()), Some(32));
    let sealed = files.get("secrets.sealed").and_then(|bytes| core_secret::custody::SealedValues::from_bytes(bytes)).expect("the sealed values");
    assert_eq!(sealed.count(), 1);
    assert!(files.values().all(|bytes| !holds(bytes, VALUE.as_bytes())), "no file of the export holds the value in the open");
    let counted = custody_of(&mut vault);
    assert_eq!((counted.len(), counted[0].id, counted[0].reveals), (1, kept.secret, reveals_before + 1), "the export is a counted reveal of the value");

    let mut restored = vault.restore_on_a_new_machine(files);
    let back = custody_of(&mut restored);
    assert_eq!((back.len(), back[0].id, back[0].state), (1, kept.secret, core_secret::ValueState::Kept), "the value is kept again under its id");
    let masked = restored.masked_by_the_keystore(&format!("Bearer {VALUE}"));
    assert!(!masked.contains(VALUE) && masked != format!("Bearer {VALUE}"), "the restored machine's keystore knows the value: {masked}");
}

fn sends() -> Vec<Route> {
    vec![Route::new("POST", "/send", |_| Answer::new(200, "queued"))]
}

/// The door of the stand-in service joined in: a build that reaches a destination leads its name to the service on
/// loopback. Nothing leaves by itself; ONE request of the vault's for that name (a made-up login the Owner keeps
/// and uses once through the broker) is seen by the service once, under the name.
#[test]
fn a_build_that_reaches_a_destination_leads_its_name_to_the_stand_in_service() {
    let service = Service::start(sends());
    let mut vault = Vault::open(Build::default().reaching("mail.example", &service));
    let _ = refused(vault.owner_answer(Name::new("no.such_verb"), &(), vault_place()));
    keep_and_use_a_login_once(&mut vault);
    assert!(service.seen().is_empty(), "nothing leaves by itself, nor inside a call");
    vault.ticks(4);
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "the one request for the name reached the stand-in, once: {seen:?}");
    assert_eq!((seen[0].path.as_str(), seen[0].header("host"), seen[0].header("authorization")), ("/send", Some("mail.example"), Some("Bearer stand-in-token-0001")));
}

/// The door of the stand-in service over TLS: a build that reaches a destination over TLS trusts the test's own
/// throw-away authority, and the one request for the name is heard once inside a session. A build that trusts
/// ANOTHER authority makes no session with the same service: the request is not heard, and what the host wrote
/// holds no byte of the login.
#[test]
fn a_build_that_reaches_a_destination_over_tls_is_heard_once_and_only_under_the_authority_it_trusts() {
    let authority = Authority::new();
    let service = Service::start_over_tls(sends(), authority.certificate_for("mail.example"));
    let mut vault = Vault::open(Build::default().reaching_over_tls("mail.example", &service, &authority));
    keep_and_use_a_login_once(&mut vault);
    vault.ticks(4);
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "the one request for the name reached the stand-in inside a session, once: {seen:?}");
    assert_eq!((seen[0].header("host"), seen[0].header("authorization")), (Some("mail.example"), Some("Bearer stand-in-token-0001")));

    let mut other = Vault::open(Build::default().reaching_over_tls("mail.example", &service, &Authority::new()));
    keep_and_use_a_login_once(&mut other);
    other.ticks(4);
    assert_eq!(service.seen().len(), 1, "a host that trusts another authority is not heard");
    let heard = service.heard_without_a_session();
    assert!(matches!(heard.as_slice(), [hello] if !hello.is_empty() && !holds(hello, b"stand-in-token-0001")), "one connection with no session, and no byte of the login in it");
}
