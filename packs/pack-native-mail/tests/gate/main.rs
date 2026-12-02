//! The pack in a real, rooted vault through the base host and the Gate: one binary. A test of `identity`
//! (`identity_stand_in`) offers the port and calls this filler; the mail server is a stand-in on loopback.

mod identity_stand_in;
mod server_stand_in;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use identity_stand_in::{ASK, Ask};
use pack_native_mail::forms::{AddressShape, Described, PLATFORM_EMAIL, ProveRequest, ProvisionRequest, ReleaseRequest, SignalsRequest, port};
use pack_native_mail::keys::SERVER;
use proofs_host::{Build, Service, Vault, done, refused};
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
    let bytes: Vec<u8> = postcard::from_bytes(&output).expect("the filler's bytes");
    postcard::from_bytes(&bytes).expect("the port's form")
}

fn provision_request(address: &str) -> ProvisionRequest {
    ProvisionRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: address.into(), shape: AddressShape::OwnAddress, speaks_for: id("agent-1") }
}

const ADDRESS: &str = "agent@example.test";

#[test]
fn sentence_5_with_the_server_empty_the_pack_offers_no_address_and_describe_says_so() {
    let mut vault = vault_reaching(None);
    let described: Described = answer_of(ask(&mut vault, port::DESCRIBE, &()));
    assert_eq!(described, Described { platform: PLATFORM_EMAIL, shapes: Vec::new(), rotates: false, price_minor: None, currency: None });
    // Every other operation answers the port's word for a step its provider does not give.
    let (key, identity) = (id("request-1"), id("identity-1"));
    let words = [
        refused(ask(&mut vault, port::PROVISION, &provision_request(ADDRESS))).word,
        refused(ask(&mut vault, port::PROVE, &ProveRequest { key, identity, platform: PLATFORM_EMAIL, address: ADDRESS.into() })).word,
        refused(ask(&mut vault, port::RELEASE, &ReleaseRequest { key, identity, platform: PLATFORM_EMAIL, address: ADDRESS.into(), hold_until: None })).word,
        refused(ask(&mut vault, port::SIGNALS, &SignalsRequest { identity, platform: PLATFORM_EMAIL, address: ADDRESS.into(), since: None })).word,
    ];
    assert!(words.iter().all(|word| word == &port::NOT_OFFERED), "{words:?}");
}

#[test]
/// PART: the agent is refused before the risky mark is judged (it holds no power to set a key); the set-up gives
/// no agent a Grant without a hand-made Grant, which would name the key and let it through (LEAD.md, NMAIL-F2).
fn sentence_5_an_agent_that_tries_to_set_the_key_is_refused_and_the_owner_sets_it() {
    let mut vault = vault_reaching(None);
    let agent = vault.let_in_agent("Scout", Some(home()));
    let by_agent = vault.set_signed(Some(agent.key), SERVER, Value::Text(server_stand_in::HOST.into()));
    assert!(!matches!(by_agent, core_gate::types::CallAnswer::Done { .. }), "an agent changed a risky key: {by_agent:?}");
    let word = match by_agent {
        core_gate::types::CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("the agent's change was not refused: {other:?}"),
    };
    assert_eq!(word, Name::new("grant.missing_power"));
    let described: Described = answer_of(ask(&mut vault, port::DESCRIBE, &()));
    assert!(described.shapes.is_empty(), "the agent's value is not in force");
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let described: Described = answer_of(ask(&mut vault, port::DESCRIBE, &()));
    assert_eq!(described.shapes, vec![AddressShape::OwnAddress]);
    // The Owner's change is in the list of changes.
    assert!(vault.tables_holding(server_stand_in::HOST.as_bytes()).iter().any(|table| table.starts_with("setting.change")));
}

/// G19: the host of every request is the value of `nativemail.server`, which no row of the declared requests can
/// name; the Gate refuses the first read before anything leaves, and the stand-in sees nothing.
#[test]
fn sentence_1_over_the_wire_waits_for_g19_the_gate_refuses_the_host_from_a_setting() {
    let accounts = Arc::new(Mutex::new(server_stand_in::Accounts::default()));
    let service = server_stand_in::start(accounts.clone());
    let mut vault = vault_reaching(Some(&service));
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let refusal = refused(ask(&mut vault, port::PROVISION, &provision_request(ADDRESS)));
    assert_eq!(refusal.word, Name::new("gate.read_outside_not_a_read"), "{refusal:?}");
    vault.ticks_and_refusals(4);
    assert!(service.seen().is_empty(), "a request left: {:?}", service.seen().len());
    assert!(accounts.lock().unwrap().0.is_empty());
}

/// The pack keeps no row: after every operation, no stored row is of a table of its own.
#[test]
fn sentence_6_the_pack_keeps_no_row() {
    let mut vault = vault_reaching(None);
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let _ = ask(&mut vault, port::PROVISION, &provision_request(ADDRESS));
    let _ = ask(&mut vault, port::DESCRIBE, &());
    vault.ticks_and_refusals(4);
    let own = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("nativemail.")).count();
    assert_eq!(own, 0);
    // The address the provision named is in no table of this pack (an erase of the address leaves nothing here).
    assert!(vault.tables_holding(ADDRESS.as_bytes()).iter().all(|table| !table.starts_with("nativemail.")));
}

/// Owed by every pack (the guide, part 6): a second reader who must not see does not see. A member let in at the
/// vault's place holds no power over the filler's entries, nor over the call of the port: the mailbox stays unseen.
#[test]
fn sentence_6_a_member_with_no_power_learns_of_no_mailbox_through_the_filler() {
    let mut vault = vault_reaching(None);
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let mia = vault.let_in("Mia", Some(home()));
    let prove = ProveRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: ADDRESS.into() };
    let direct = vault.call_as(&mia.key, pack_native_mail::entries::PROVE, &prove, home());
    assert!(matches!(direct, core_gate::types::CallAnswer::Refused { .. }), "a member called the entry: {direct:?}");
    let asked: Ask = (port::PROVE, postcard::to_allocvec(&prove).expect("a form"));
    let through = vault.call_as(&mia.key, ASK, &asked, home());
    assert!(matches!(through, core_gate::types::CallAnswer::Refused { .. }), "a member reached the port: {through:?}");
}

/// Owed by every pack: close, reopen and tick give the same result, once.
#[test]
fn close_reopen_and_tick_give_the_same_description_once() {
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
    vault.never_ask_for_reversible_work();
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
