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
    postcard::from_bytes(&output).expect("the port's form")
}

fn provision_request(address: &str) -> ProvisionRequest {
    ProvisionRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: address.into(), shape: AddressShape::OwnAddress, speaks_for: id("agent-1") }
}

const ADDRESS: &str = "agent@example.test";

/// The mailbox this pack derives for `identity-1`: the only name `provision` makes.
fn derived_address() -> String {
    format!("{}@{}", pack_native_mail::wire::derived_local_part(id("identity-1")), server_stand_in::DOMAIN)
}

#[test]
fn sentence_5_with_the_server_empty_the_pack_offers_no_address_and_describe_says_so() {
    let mut vault = vault_reaching(None);
    let described: Described = answer_of(ask(&mut vault, port::DESCRIBE, &()));
    assert_eq!(described, Described { platform: PLATFORM_EMAIL, shapes: Vec::new(), rotates: false, price_minor: None, currency: None });
    // Every other operation answers the port's word for a step its provider does not give.
    let (key, identity) = (id("request-1"), id("identity-1"));
    let words = [
        refused(ask(&mut vault, port::PROVISION, &provision_request(ADDRESS))).word,
        refused(ask(&mut vault, port::PROVE, &ProveRequest { key, identity, platform: PLATFORM_EMAIL, address: ADDRESS.into(), reference: Vec::new() })).word,
        refused(ask(&mut vault, port::RELEASE, &ReleaseRequest { key, identity, platform: PLATFORM_EMAIL, address: ADDRESS.into(), hold_until: None, reference: Vec::new() })).word,
        refused(ask(&mut vault, port::SIGNALS, &SignalsRequest { identity, platform: PLATFORM_EMAIL, address: ADDRESS.into(), since: None })).word,
    ];
    assert!(words.iter().all(|word| word == &port::NOT_OFFERED), "{words:?}");
}

#[test]
/// An agent with no power to set a key is refused; the Owner's value is in force at once (the risky mark itself:
/// `sentence_5_an_agent_holding_setting_set_is_refused_the_risky_key`); the list of changes holds the Owner's change
/// of this key to that host, read from its row. The routing of requests to that host is not reached (G19).
fn sentence_5_an_agent_is_refused_the_key_and_the_owners_change_is_in_the_list_of_changes() {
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
    // The Owner's change is in the list of changes: this key, to this host, under no Grant (the Owner's own).
    let changes: Vec<core_setting::ChangeRow> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == core_setting::TABLE_CHANGE).map(|(_, row)| row.read_in_form().expect("a row of the list of changes")).collect();
    let owners = |c: &core_setting::ChangeRow| c.key == SERVER && c.under.is_none() && matches!(&c.of, core_setting::ChangeOf::Value { to: Some(Value::Text(host)), .. } if host == server_stand_in::HOST);
    assert_eq!(changes.iter().filter(|c| owners(c)).count(), 1, "{changes:?}");
}

/// G19: the host of every request is the value of `nativemail.server`, which no row of the declared requests can
/// name; the Gate refuses the first read before anything leaves, and the stand-in sees nothing. Sentence 1 is NOT
/// PASSED: this proves the refusal only.
#[test]
fn the_gate_refuses_the_first_read_to_the_host_a_setting_names_and_nothing_leaves() {
    let accounts = Arc::new(Mutex::new(server_stand_in::Accounts::default()));
    let service = server_stand_in::start(accounts.clone());
    let mut vault = vault_reaching(Some(&service));
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let refusal = refused(ask(&mut vault, port::PROVISION, &provision_request(&derived_address())));
    assert_eq!(refusal.word, Name::new("gate.read_outside_not_a_read"), "{refusal:?}");
    vault.ticks_and_refusals(4);
    assert!(service.seen().is_empty(), "a request left: {:?}", service.seen().len());
    assert!(accounts.lock().unwrap().0.is_empty());
}

/// The pack declares one kind, the row per make key (no account, no address, no name), and no stored row is of a
/// table of its own after a provision that G19 stops before any make, and a describe. It reaches no make, so it says
/// nothing of the make's row (whose life is proved at the body: `tests_body.rs`). No mailbox is reached (G19): the
/// erase of sentence 6 is NOT PASSED.
#[test]
fn the_pack_declares_one_kind_and_keeps_no_row_while_g19_stops_the_make() {
    assert!(pack_native_mail::declaration().kinds.iter().map(|k| k.name.clone()).eq([pack_native_mail::kinds::MAKE]));
    let mut vault = vault_reaching(None);
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let _ = ask(&mut vault, port::PROVISION, &provision_request(&derived_address()));
    let _ = ask(&mut vault, port::DESCRIBE, &());
    vault.ticks_and_refusals(4);
    let own = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("nativemail.")).count();
    assert_eq!(own, 0);
    // The address the provision named is in no table of this pack (an erase of the address leaves nothing here).
    assert!(vault.tables_holding(derived_address().as_bytes()).iter().all(|table| !table.starts_with("nativemail.")));
}

/// A member let in at the vault's place holds no power over the filler's entries, nor over the stand-in's call of
/// the port. No mailbox exists and `identity.read` is not on `rebuild`: the second reader of sentence 6 is NOT PASSED.
#[test]
fn a_member_without_the_powers_is_refused_the_entry_and_the_port() {
    let mut vault = vault_reaching(None);
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let member = vault.let_in("member-1", Some(home()));
    let prove = ProveRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: ADDRESS.into(), reference: Vec::new() };
    let direct = vault.call_as(&member.key, pack_native_mail::entries::PROVE, &prove, home());
    assert!(matches!(direct, core_gate::types::CallAnswer::Refused { .. }), "a member called the entry: {direct:?}");
    let asked: Ask = (port::PROVE, postcard::to_allocvec(&prove).expect("a form"));
    let through = vault.call_as(&member.key, ASK, &asked, home());
    assert!(matches!(through, core_gate::types::CallAnswer::Refused { .. }), "a member reached the port: {through:?}");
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

/// HIGH 2 of the reading, the door: the Owner's provision of a name that is not the derived one is refused with the
/// pack's word before anything is read or journalled; the stand-in sees nothing and holds no account.
#[test]
fn a_provision_of_a_name_that_is_not_derived_is_refused_and_nothing_leaves() {
    let accounts = Arc::new(Mutex::new(server_stand_in::Accounts::default()));
    let service = server_stand_in::start(accounts.clone());
    let mut vault = vault_reaching(Some(&service));
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let refusal = refused(ask(&mut vault, port::PROVISION, &provision_request(ADDRESS)));
    assert_eq!(refusal.word, pack_native_mail::body::NAME_NOT_DERIVED, "{refusal:?}");
    vault.ticks_and_refusals(4);
    assert!(service.seen().is_empty() && accounts.lock().unwrap().0.is_empty());
}

/// HIGH 4 of the reading, the door: under the shipped defaults an agent's provision is HELD for a person's yes, again
/// after the Owner said yes to the agent's ask of `identity`, and nothing leaves. The core asks for every write of an
/// agent, so this door holds under any class; the class and the undo are `provision_is_declared_one_way_and_not_reversible_work`.
#[test]
fn an_agents_provision_under_the_defaults_is_held_and_nothing_leaves() {
    let accounts = Arc::new(Mutex::new(server_stand_in::Accounts::default()));
    let service = server_stand_in::start(accounts.clone());
    let mut vault = vault_reaching(Some(&service));
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let agent = vault.let_in_agent("Scout", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(agent.person), None, &[ASK, pack_native_mail::entries::PROVISION], core_grant::Reach::Vault);
    let asked: Ask = (port::PROVISION, postcard::to_allocvec(&provision_request(&derived_address())).expect("a form"));
    let answer = vault.call_as(&agent.key, ASK, &asked, home());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "an agent's ask was not held: {answer:?}");
    // The Owner says yes to the agent's ask of `identity`; the filler's make, one-way, is held again for a person.
    vault.confirm_the_one_open_ask();
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1, "the agent's provision waits for a person's yes: {asks:?}");
    // LOW of the third reading: the ask is the filler's make (one-way, `outbound_send`), not the caller's own.
    assert_eq!(asks[0].class, core_pack_api::decls::checkin::classes::OUTBOUND_SEND, "the ask is the provision's: {asks:?}");
    assert!(service.seen().is_empty() && accounts.lock().unwrap().0.is_empty());
}

/// The REAL offerer (`pack-channel-identity`) drives this filler: the Owner's request of a mailbox for an agent, at
/// the domain alone, reaches `describe` and `provision` here; the provision's first read is stopped at the Gate (G19),
/// nothing leaves, no make is journalled, and no row of this pack stands. The made, not made and doubt doors of
/// `make_told` through the offerer need a make that left: NOT PASSED (G19); they are proved at the body.
#[test]
fn the_real_offerers_request_reaches_this_filler_and_g19_stops_its_first_read() {
    use pack_channel_identity::forms::{AddressShape as Shape, Face, RequestArgs};
    let accounts = Arc::new(Mutex::new(server_stand_in::Accounts::default()));
    let service = server_stand_in::start(accounts.clone());
    let build = Build::default().with_pack(pack_channel_identity::declaration(), pack_channel_identity::body()).with_pack(pack_native_mail::declaration(), pack_native_mail::body()).reaching(server_stand_in::HOST, &service);
    let mut vault = Vault::open(build);
    vault.install(&pack_channel_identity::declaration());
    vault.install(&pack_native_mail::declaration());
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let scout = vault.let_in_agent("Scout", Some(home()));
    let speaks_for = core_pack_api::decls::grant::Holder::person(scout.person).id;
    let args = RequestArgs { provider: pack_native_mail::PACK, platform: Name::new("email"), address: server_stand_in::DOMAIN.into(), shape: Shape::OwnAddress, face: Face::AgentNamedAddress, speaks_for, facet: None };
    let refusal = refused(vault.owner_answer(pack_channel_identity::verbs::REQUEST, &args, home()));
    assert_eq!(refusal.word, Name::new("gate.read_outside_not_a_read"), "the session read of this filler is the first to be stopped: {refusal:?}");
    vault.ticks_and_refusals(4);
    assert!(service.seen().is_empty(), "a request left: {:?}", service.seen().len());
    assert!(accounts.lock().unwrap().0.is_empty());
    let own = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("nativemail.")).count();
    assert_eq!(own, 0, "no make was journalled, so no row of the make stands");
}
