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
/// of this key to that host, read from its row. No login is named here, so nothing is sent (the requests to that host
/// with the login bound: `with_the_login_bound_each_request_fits_its_row_and_goes_to_the_bindings_destination`).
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

/// The pack declares one kind, the row per make key (no account, no address, no name), and no stored row is of a
/// table of its own after a provision stopped before any make (no login is named: `nativemail.login` is empty), and a
/// describe. The make's row through the base host: the two doors with the login bound. The erase of sentence 6 is
/// NOT PASSED (NMAIL-ROW-WITH-ADDRESS, for an outcome never told).
#[test]
fn the_pack_declares_one_kind_and_keeps_no_row_while_no_make_leaves() {
    assert!(pack_native_mail::declaration().kinds.iter().map(|k| k.name.clone()).eq([pack_native_mail::kinds::MAKE]));
    let mut vault = vault_reaching(None);
    done(vault.set_signed(None, SERVER, Value::Text(server_stand_in::HOST.into())), &Name::new("setting.set"));
    let _ = ask(&mut vault, port::PROVISION, &provision_request(&derived_address()));
    let _ = ask(&mut vault, port::DESCRIBE, &());
    vault.ticks_and_refusals(4);
    assert_eq!(own_rows(&mut vault), 0);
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
/// the domain alone, reaches `describe` and `provision` here; with no kept login named (`nativemail.login` empty) the
/// provision sends nothing and answers the port's word, nothing leaves, no make is journalled, and no row of this pack
/// stands. The made, not made and doubt doors of `make_told` through the offerer are proved at the body.
#[test]
fn the_real_offerers_request_reaches_this_filler_and_with_no_login_named_nothing_leaves() {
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
    assert_eq!(refusal.word, port::NOT_OFFERED, "no login is named: {refusal:?}");
    vault.ticks_and_refusals(4);
    assert!(service.seen().is_empty(), "a request left: {:?}", service.seen().len());
    assert!(accounts.lock().unwrap().0.is_empty());
    let own = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("nativemail.")).count();
    assert_eq!(own, 0, "no make was journalled, so no row of the make stands");
}

/// The rows of the pack's requests, sorted as the Gate sorts them (`core_secret::broker::classify_for`, which the
/// Gate's request check calls): every shape `wire` builds, under the server's login to its own host, fits a row as a
/// read; the same shapes with no login, the login sent to another host, and the other shapes the server's session
/// names (its download and upload paths, a slashed interface path, another method) fit none and are refused
/// `gate.request_not_declared` at the call, before anything leaves.
#[test]
fn every_shape_the_wire_builds_fits_a_row_at_the_bound_logins_destination_and_no_other_does() {
    use core_secret::broker::{Classified, OutsideRequest, RequestClass, classify_for};
    use pack_native_mail::wire;
    let table = pack_native_mail::declaration().requests;
    let host = server_stand_in::HOST;
    let sorted = |frame: &core_pack_api::RequestFrame| classify_for(&table, &OutsideRequest { host: frame.host.clone(), method: frame.method.clone(), path: frame.path.clone() }, frame.login.as_ref().map(|l| &l.destination));
    let key = id("request-1");
    let calls = [wire::domain_query("c7"), wire::domain_get("c7", &["d1".into()]), wire::account_query("c7", "agent", "d1"), wire::account_get("c7", "a1"), wire::account_make("c7", key, "agent", "d1")];
    let login = id("server-login");
    let mut frames = vec![wire::session(host, login)];
    frames.extend(calls.into_iter().map(|(method, arguments)| wire::call(host, login, wire::API_PATH, method, arguments)));
    for frame in &frames {
        assert_eq!(sorted(frame), Classified::Listed(RequestClass::Read), "{} {}", frame.method, frame.path);
    }
    let session = wire::session(host, login);
    let other_host = core_pack_api::RequestFrame { host: "other.example.test".into(), ..session.clone() };
    let undeclared = [
        core_pack_api::RequestFrame { login: None, ..session.clone() },
        other_host,
        core_pack_api::RequestFrame { method: "POST".into(), ..session.clone() },
        core_pack_api::RequestFrame { path: "/jmap/download/c7/b1/name".into(), ..session.clone() },
        core_pack_api::RequestFrame { method: "POST".into(), path: "/jmap/upload/c7".into(), ..session.clone() },
        core_pack_api::RequestFrame { method: "PUT".into(), path: wire::API_PATH.into(), ..session.clone() },
        core_pack_api::RequestFrame { method: "POST".into(), path: "/jmap/other".into(), ..session },
    ];
    for frame in &undeclared {
        assert_eq!(sorted(frame), Classified::Unlisted, "{} {}{} with login {:?}", frame.method, frame.host, frame.path, frame.login.is_some());
    }
}
