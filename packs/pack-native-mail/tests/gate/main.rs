//! The pack in a real, rooted vault through the base host and the Gate: one binary. A test of `identity`
//! (`identity_stand_in`) offers the port and calls this filler; the mail server is a stand-in on loopback.

mod identity_stand_in;
mod server_stand_in;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use identity_stand_in::{ASK, Ask};
use pack_native_mail::forms::{AddressShape, Described, PLATFORM_EMAIL, ProveRequest, ProvisionRequest, port};
use pack_native_mail::keys::SERVER;
use proofs_host::{Build, Service, Vault, done};
use std::sync::{Arc, Mutex};

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("nativemail.test"), &[b"home"]))
}

fn id(text: &str) -> Id {
    Id::of(Purpose::new("nativemail.test"), &[text.as_bytes()])
}

/// A rooted vault with the stand-in `identity` and this pack, each installed with the core's verb and one tick.
fn vault_reaching(service: Option<&Service>) -> Vault {
    let mut build = Build::default().with_pack(identity_stand_in::declaration(), identity_stand_in::body()).with_pack(pack_native_mail::declaration(), pack_native_mail::body());
    if let Some(service) = service {
        build = build.reaching(server_stand_in::HOST, service);
    }
    let mut vault = Vault::open(build);
    vault.install(&identity_stand_in::declaration());
    vault.install(&pack_native_mail::declaration());
    vault
}

fn ask<T: serde::Serialize>(vault: &mut Vault, operation: Name, request: &T) -> core_gate::types::CallAnswer {
    let asked: Ask = (operation, postcard::to_allocvec(request).expect("a form"));
    vault.owner_answer(ASK, &asked, home())
}

fn answer_of<T: serde::de::DeserializeOwned>(answer: core_gate::types::CallAnswer) -> T {
    let (output, _) = done(answer, &ASK);
    postcard::from_bytes(&output).expect("the port's form")
}

fn provision_request(address: &str) -> ProvisionRequest {
    ProvisionRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: address.into(), shape: AddressShape::OwnAddress, speaks_for: id("agent-1") }
}

/// The mailbox this pack derives for `identity-1`: the only name `provision` makes.
fn derived_address() -> String {
    format!("{}@{}", pack_native_mail::wire::derived_local_part(id("identity-1")), server_stand_in::DOMAIN)
}

/// The Owner keeps the stand-in server's key and binds it, as the setup skill says, to the account and destination of
/// the pack's handle for its two entries that send.
fn keep_the_servers_login(vault: &mut Vault) -> Id {
    use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
    use core_secret::broker::{Binding, Destination, Placement};
    let account = pack_native_mail::server_login(server_stand_in::HOST);
    let bindings = [pack_native_mail::entries::PROVISION, pack_native_mail::entries::PROVE].map(|purpose| Binding { account, destination: Destination { host: server_stand_in::HOST.into(), subdomains: false }, purpose }).to_vec();
    let kept: PutDone = vault.owner(Name::new("secret.put"), &PutArgs { bindings, placement: Placement::BearerHeader, paid: false, value: server_stand_in::KEY.as_bytes().to_vec() }, core_vault::log::log_place());
    kept.secret.0
}

/// The rows at the bound login's destination, through the Gate, with the server's login kept and bound and named by
/// `nativemail.login`: every request of the provision fits its row, leaves to the binding's destination alone with the
/// login placed by the broker, and the stand-in makes the one account. Sentence 7: no request asks an update or a
/// destroy, and the login's value is in no request's body, no stored row (the kept answers among them) and no receipt. The make's outcome is told (`created`), the
/// stand-in offerer takes `make_told`, no tick refuses anything, and the make's row is gone.
#[test]
fn with_the_login_bound_each_request_fits_its_row_and_goes_to_the_bindings_destination() {
    let accounts = Arc::new(Mutex::new(server_stand_in::Accounts::default()));
    let service = server_stand_in::start(accounts.clone());
    let mut vault = vault_reaching(Some(&service));
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let kept = keep_the_servers_login(&mut vault);
    done(vault.set_signed(None, pack_native_mail::keys::LOGIN, Value::Text(core_pack_api::base::hex::encode(&kept.to_stored()))), &Name::new("setting.set"));
    let answer = ask(&mut vault, port::PROVISION, &provision_request(&derived_address()));
    assert!(matches!(answer, core_gate::types::CallAnswer::Done { .. }), "the provision answered: {answer:?}");
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.is_empty(), "a tick refused: {refusals:?}");
    let seen = service.seen();
    let shapes: Vec<(String, String)> = seen.iter().map(|s| (s.method.clone(), s.path.clone())).collect();
    assert!(seen.iter().all(|s| s.header("authorization") == Some(&*format!("Bearer {}", server_stand_in::KEY))), "the broker placed the login");
    assert_eq!(shapes.first(), Some(&("GET".to_string(), pack_native_mail::wire::SESSION_PATH.to_string())));
    assert!(shapes[1..].iter().all(|s| s == &("POST".to_string(), pack_native_mail::wire::API_PATH.to_string())), "{shapes:?}");
    assert_eq!(accounts.lock().unwrap().0.len(), 1, "the make left once and made one account");
    // Sentence 7: no body the server saw asks an update or a destroy of an account; the login's value is in no
    // receipt and in no stored row but the core's sealed keeping of it.
    let asks = |s: &proofs_host::Seen, word: &str| serde_json::from_slice::<serde_json::Value>(&s.body).is_ok_and(|b| b["methodCalls"].as_array().into_iter().flatten().any(|c| c[1].get(word).is_some()));
    assert!(!seen.iter().any(|s| asks(s, "update") || asks(s, "destroy")), "an update or a destroy left");
    let key = server_stand_in::KEY.as_bytes();
    assert!(!seen.iter().any(|s| s.body.windows(key.len()).any(|w| w == key)), "a request's body holds the login");
    assert!(!receipts.iter().any(|r| format!("{r:?}").contains(server_stand_in::KEY)), "a receipt holds the login");
    assert_eq!(vault.tables_holding(key), Vec::<String>::new(), "a stored row or receipt holds the login's bytes");
    assert_eq!(own_rows(&mut vault), 0, "the told make's row is gone");
}

/// The rows of this pack's own tables that stand.
fn own_rows(vault: &mut Vault) -> usize {
    vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("nativemail.")).count()
}

/// Sentence 2, the door of the second reading: the make leaves once and its answer is lost on the way back (the
/// connection closes with no byte); the vault is closed, reopened and ticked; the Owner's `prove` through the
/// stand-in `identity`, with the reference the provision handed back, reads the account back (`Held`); the server
/// holds ONE account. The told doubt tells the offerer nothing and the make's row goes with it, so a `provision` asked
/// again under the same key reads the server, answers `Held`, and sends no second make. (Asked again BEFORE an outcome
/// is told it sends nothing at all: `a_provision_asked_again_under_one_key_sends_nothing_and_answers_from_the_makes_row`.)
#[test]
fn sentence_2_a_make_whose_answer_is_lost_is_proved_after_a_reopen_and_never_sent_again() {
    use pack_native_mail::forms::{Proved, Provisioned};
    let accounts = Arc::new(Mutex::new(server_stand_in::Accounts::default()));
    let service = server_stand_in::start_losing_the_makes_answer(accounts.clone());
    let mut vault = vault_reaching(Some(&service));
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let kept = keep_the_servers_login(&mut vault);
    done(vault.set_signed(None, pack_native_mail::keys::LOGIN, Value::Text(core_pack_api::base::hex::encode(&kept.to_stored()))), &Name::new("setting.set"));
    let first: Provisioned = answer_of(ask(&mut vault, port::PROVISION, &provision_request(&derived_address())));
    let Provisioned::Unknown { reference } = first else { panic!("the make's outcome is not known at the provision: {first:?}") };
    let (_, before) = vault.ticks_and_refusals(2);
    vault.reopen();
    let (_, after) = vault.ticks_and_refusals(4);
    assert!(before.is_empty() && after.is_empty(), "a tick refused: {before:?} {after:?}");
    assert_eq!(own_rows(&mut vault), 0, "the told doubt left the make's row");
    vault.reopen();
    let makes = || service.seen().iter().filter(|s| String::from_utf8_lossy(&s.body).contains("x:Account/set")).count();
    assert_eq!((makes(), accounts.lock().unwrap().0.len()), (1, 1), "the make left once and its answer was lost");
    let prove = ProveRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: derived_address(), reference };
    let proved: Proved = answer_of(ask(&mut vault, port::PROVE, &prove));
    assert!(matches!(&proved, Proved::Held { .. }), "the Owner's prove did not read the account back: {proved:?}");
    let again: Provisioned = answer_of(ask(&mut vault, port::PROVISION, &provision_request(&derived_address())));
    vault.ticks_and_refusals(4);
    assert!(matches!(&again, Provisioned::Held { .. }), "asked again: read back from the server: {again:?}");
    assert_eq!((makes(), accounts.lock().unwrap().0.len()), (1, 1), "a provision asked again sent a second make");
}

/// The Owner's server Setting stands after a close, a reopen and ticks: the description is the same.
#[test]
fn the_owners_server_setting_stands_after_reopen_and_ticks() {
    let mut vault = vault_reaching(None);
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let before: Described = answer_of(ask(&mut vault, port::DESCRIBE, &()));
    vault.reopen();
    vault.ticks_and_refusals(4);
    let after: Described = answer_of(ask(&mut vault, port::DESCRIBE, &()));
    assert_eq!((before.shapes.clone(), after), (vec![AddressShape::OwnAddress], before));
}

/// Sentence 5, the risky mark itself: an agent the Owner gave `setting.set` (and not the key's own power) is
/// still refused the risky key (`setting.risky_needs_owner`), and the refusal names the Setting.
#[test]
fn sentence_5_an_agent_holding_setting_set_is_refused_the_risky_key() {
    let mut vault = vault_reaching(None);
    let agent = vault.let_in_agent("Scout", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(agent.person), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let by_agent = vault.set_signed(Some(agent.key), SERVER, Value::Text(server_stand_in::HOST.into()));
    let refusal = match by_agent {
        core_gate::types::CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("the agent's change of a risky key was not refused: {other:?}"),
    };
    assert_eq!(refusal.word, Name::new("setting.risky_needs_owner"));
    assert!(refusal.why.contains(SERVER.as_str()), "the refusal names the Setting: {refusal:?}");
    let described: Described = answer_of(ask(&mut vault, port::DESCRIBE, &()));
    assert!(described.shapes.is_empty(), "the agent's value is not in force");
}
