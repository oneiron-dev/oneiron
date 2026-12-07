//! The pure parts: the forms of the port byte for byte, the wire's requests and the reading of its answers, the
//! ported rules as properties, and the pace table.

use crate::forms::*;
use crate::wire::{self, Fault};
use crate::server_port;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{CompiledBody, FarAnswer, LookUpVerdict};
use proptest::prelude::*;
use serde_json::{Value, json};

/// A made-up id of the server's kept login.
fn login() -> Id {
    id("server-login")
}

fn id(text: &str) -> Id {
    Id::of(Purpose::new("nativemail.test"), &[text.as_bytes()])
}

fn enc<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn ok(body: Value) -> FarAnswer {
    FarAnswer { status: 200, body: body.to_string().into_bytes(), ..Default::default() }
}

/// The guide's mistake 15: one request and one answer of each operation, byte for byte against the names file of
/// `identity` (fields in the order written there, an enum by the index of its variant, every `None` written).
#[test]
fn the_forms_of_identity_provider_are_byte_for_byte_those_of_the_names_file() {
    let (k, i, s) = (id("key"), id("identity"), id("speaks-for"));
    let email = enc(&PLATFORM_EMAIL);
    let address = enc(&"agent@example.test");
    let described = Described { platform: PLATFORM_EMAIL, shapes: vec![AddressShape::OwnAddress], rotates: false, price_minor: None, currency: None };
    assert_eq!(enc(&described), [email.clone(), vec![1, 0, 0, 0, 0]].concat());
    let provision = ProvisionRequest { key: k, identity: i, platform: PLATFORM_EMAIL, address: "agent@example.test".into(), shape: AddressShape::OwnAddress, speaks_for: s };
    assert_eq!(enc(&provision), [enc(&k), enc(&i), email.clone(), address.clone(), vec![0], enc(&s)].concat());
    assert_eq!(enc(&Provisioned::Held { login: None, reference: vec![9] }), vec![0, 0, 1, 9]);
    assert_eq!(enc(&Provisioned::Unknown { reference: vec![9] }), vec![2, 1, 9]);
    assert_eq!(enc(&Provisioned::Failed { reason: "x".into() }), vec![3, 1, b'x']);
    // NAMES-GAP[channel-identity]: `reference` last, as the lead ordered it into the names of `identity`.
    let prove = ProveRequest { key: k, identity: i, platform: PLATFORM_EMAIL, address: "agent@example.test".into(), reference: vec![9] };
    assert_eq!(enc(&prove), [enc(&k), enc(&i), email.clone(), address.clone(), vec![1, 9]].concat());
    // The lead's ruling on HIGH 3: the checked account's reference at the END of `Proved::Held`.
    assert_eq!(enc(&Proved::Held { login: None, reference: vec![9] }), vec![0, 0, 1, 9]);
    assert_eq!(enc(&Proved::CannotTell), vec![2]);
    assert_eq!(enc(&Proved::NotHeld), vec![1]);
    let release = ReleaseRequest { key: k, identity: i, platform: PLATFORM_EMAIL, address: "agent@example.test".into(), hold_until: Some(Moment(5)), reference: Vec::new() };
    assert_eq!(enc(&release), [enc(&k), enc(&i), email.clone(), address.clone(), vec![1, 5, 0]].concat());
    assert_eq!(enc(&Released::Leaving), vec![1]);
    let signals = SignalsRequest { identity: i, platform: PLATFORM_EMAIL, address: "agent@example.test".into(), since: None };
    assert_eq!(enc(&signals), [enc(&i), email, address, vec![0]].concat());
    let seen = SignalsSeen { signals: vec![SignalIn { sort: SignalSort::Bounce, id: "r".into(), at: Moment(7) }] };
    assert_eq!(enc(&seen), vec![1, 1, 1, b'r', 7]);
}

/// The make's body, byte for byte as the old driver's `raw_call` sent it (`reqwest`'s `.json` writes `serde_json`'s
/// bytes); the frame names the kept login by its handle and has no authorization header of its own. Where the
/// broker places the key is proved through the base host (`with_the_login_bound_each_request_fits_its_row_and_goes_to_the_bindings_destination`).
#[test]
fn the_make_frame_is_the_old_drivers_body_and_names_the_login_only_by_its_handle() {
    // The old body, but the account is the session's management account (HIGH 2) and the creation id is the request
    // key's (MED 4): the same request makes the same bytes.
    let key = id("request-1");
    let (method, args) = wire::account_make("c7", key, "agent", "d1");
    let frame = wire::call("mail.example.test", login(), "/jmap", method, args);
    let old = format!(r#"{{"methodCalls":[["x:Account/set",{{"accountId":"c7","create":{{"{}":{{"@type":"User","domainId":"d1","name":"agent"}}}}}},"mail"]],"using":["urn:ietf:params:jmap:core","urn:ietf:params:jmap:mail","urn:ietf:params:jmap:submission","urn:stalwart:jmap"]}}"#, wire::creation_id(key));
    assert_eq!(String::from_utf8(frame.body.clone()).unwrap(), old);
    assert_eq!(wire::account_make("c7", key, "agent", "d1"), wire::account_make("c7", key, "agent", "d1"));
    assert_ne!(wire::creation_id(key), wire::creation_id(id("request-2")));
    assert_eq!((frame.method.as_str(), frame.path.as_str(), frame.host.as_str()), ("POST", "/jmap", "mail.example.test"));
    assert!(frame.headers.iter().all(|(name, _)| !name.eq_ignore_ascii_case("authorization")));
    let login = frame.login.expect("the server's kept login, by its handle");
    assert_eq!((login.login, login.account, login.destination.host.as_str(), login.destination.subdomains), (self::login(), crate::server_login("mail.example.test"), "mail.example.test", false));
}

proptest! {
    /// No request this wire builds carries a `destroy` or an `update`, and none is a `DELETE`: the frames only.
    #[test]
    fn no_request_this_wire_builds_destroys_or_updates(name in "[a-z0-9._-]{1,20}", ident in "[a-zA-Z0-9]{1,20}") {
        let built = [wire::domain_query("c7"), wire::domain_get("c7", std::slice::from_ref(&ident)), wire::account_query("c7", &name, &ident), wire::account_get("c7", &ident), wire::account_make("c7", id(&ident), &name, &ident)];
        for (method, args) in built {
            prop_assert!(args.get("destroy").is_none() && args.get("update").is_none());
            let frame = wire::call("mail.example.test", login(), "/jmap", method, args);
            prop_assert_eq!(frame.method.as_str(), "POST");
            prop_assert!(!String::from_utf8(frame.body).unwrap().contains("\"destroy\""));
        }
        let session = wire::session("mail.example.test", login());
        prop_assert_eq!(session.method.as_str(), "GET");
    }

    /// The interface's address is taken from the session only on the server's own origin (old `require_same_origin`).
    #[test]
    fn the_api_address_is_kept_only_on_the_same_origin(other in "[a-z]{1,12}\\.(test|example)", path in "/[a-z]{1,8}/") {
        let (caps, accounts, primary) = server_session_parts();
        let session = |api: String| ok(json!({"capabilities": caps, "accounts": accounts, "primaryAccounts": primary, "apiUrl": api, "downloadUrl": "/d"}));
        // MED 18: the path is kept without its final slash (the server routes both).
        let sent = wire::Interface { path: path.trim_end_matches('/').to_string(), account: "c7".into() };
        prop_assert_eq!(wire::interface("mail.example.test", &session(format!("https://mail.example.test{path}"))), Ok(sent.clone()));
        prop_assert_eq!(wire::interface("mail.example.test", &session(path.clone())), Ok(sent.clone()));
        prop_assume!(other != "mail.example.test");
        prop_assert_eq!(wire::interface("mail.example.test", &session(format!("https://{other}{path}"))), Err(Fault::OtherOrigin));
        prop_assert_eq!(wire::interface("mail.example.test", &session(format!("https://u@mail.example.test{path}"))), Err(Fault::OtherOrigin));
        prop_assert_eq!(wire::interface("mail.example.test", &session(format!("http://mail.example.test{path}"))), Err(Fault::OtherOrigin));
        prop_assert_eq!(wire::interface("mail.example.test", &session(format!("//{other}{path}"))), Err(Fault::OtherOrigin));
        // Joined by the URL library as the old `session_url.join` did: the default port, a host in capitals and a
        // relative path are the same origin; another port, a query or a fragment are not kept.
        prop_assert_eq!(wire::interface("mail.example.test", &session(format!("https://MAIL.example.test:443{path}"))), Ok(sent.clone()));
        prop_assert_eq!(wire::interface("mail.example.test", &session(format!("..{path}"))), Ok(sent.clone()));
        prop_assert_eq!(wire::interface("mail.example.test", &session(format!("https://mail.example.test:8443{path}"))), Err(Fault::OtherOrigin));
        prop_assert_eq!(wire::interface("mail.example.test", &session(format!("{path}?x=1"))), Err(Fault::OtherOrigin));
        // Old `connect`: a session with no download address is refused.
        prop_assert_eq!(wire::interface("mail.example.test", &ok(json!({"capabilities": caps, "accounts": accounts, "primaryAccounts": primary, "apiUrl": path}))), Err(Fault::Unreadable));
    }

    /// Old `mailbox_local_part` (32 hex digits): a derived `mail-<32 hex>` local part is the identity's own or it is
    /// refused; the derived name of an id fits a local part (37 bytes of 64).
    #[test]
    fn a_derived_mailbox_is_its_own_identitys_only(a in "[a-z]{1,8}", b in "[a-z]{1,8}") {
        prop_assume!(a != b);
        let (mine, other) = (id(&a), id(&b));
        let address = format!("{}@Example.Test", wire::derived_local_part(mine).to_uppercase());
        prop_assert_eq!(wire::mailbox_parts(&address, mine), Ok((wire::derived_local_part(mine), "example.test".to_string())));
        prop_assert_eq!(wire::mailbox_parts(&address, other), Err(Fault::AddressUnfit));
        prop_assert_eq!(wire::mailbox_parts(&format!("{a}.{b}@Example.Test"), mine), Ok((format!("{a}.{b}"), "example.test".to_string())));
    }

    /// The make declares no look-up, and whatever far answer is handed to the body (the contract's own reading: the
    /// pack does not repeat it), it cannot tell (never "taken", never "not there").
    #[test]
    fn the_make_declares_no_look_up_and_no_answer_is_read_as_one(ids in proptest::collection::vec("[a-z0-9]{1,6}", 0..3), status in 200u16..600) {
        let made = crate::declaration().ports_offered.iter().flat_map(|p| p.operations.iter()).filter(|op| op.name == server_port::MAKE).map(|op| op.look_up).collect::<Vec<_>>();
        prop_assert_eq!(made, vec![false]);
        let answer = FarAnswer { status, body: json!({"methodResponses": [["x:Account/query", {"ids": ids}, "mail"]]}).to_string().into_bytes(), ..Default::default() };
        prop_assert_eq!(crate::body().read_look_up(&server_port::MAKE, &answer), LookUpVerdict::CannotTell);
    }
}

fn report() -> crate::report::Report {
    crate::report::Report { observation: "obs-1".into(), evidence: id("host-record"), address: "agent@example.test".into(), delivered: 10, bounces: 1, complaints: 2, replies: 3, out_of_office: 1, at: Moment(9) }
}

fn verified() -> crate::report::Told {
    crate::report::Told { evidence_record: Some(id("host-record")), ..Default::default() }
}

/// The identity's own facts: an email address of its own, not delegated, on the server's domain.
fn me() -> crate::report::OwnIdentity {
    crate::report::OwnIdentity { id: id("identity-1"), platform: PLATFORM_EMAIL, address: "agent@example.test".into(), delegated: false }
}

/// Old `reputation.rs` `project` 71-75: a report is told only whole.
#[test]
fn a_report_is_told_only_whole() {
    use crate::report::{Report, report_fits};
    let fit = report();
    assert_eq!(report_fits(&fit, &me(), "example.test", &verified()), Ok(true));
    let unfit = [
        Report { observation: " ".into(), ..fit.clone() },
        Report { observation: "o".repeat(257), ..fit.clone() },
        Report { delivered: 0, bounces: 0, complaints: 0, replies: 0, out_of_office: 0, ..fit.clone() },
        Report { complaints: 11, ..fit.clone() },
        Report { replies: 10, out_of_office: 1, ..fit },
    ];
    for report in unfit {
        assert_eq!(report_fits(&report, &me(), "example.test", &verified()), Err(Fault::Unreadable), "{report:?}");
    }
}

/// MED 9 of the third reading, old `reputation.rs` 158-177: the identity's OWN facts decide, one refusal each: a
/// platform that is not email, a delegated account, an own address off the server's domain or another identity's
/// derived mailbox, and a report whose address is not the identity's own.
#[test]
fn a_report_is_told_only_of_the_identitys_own_email_mailbox_on_the_servers_domain() {
    use crate::report::{OwnIdentity, Report, report_fits};
    let refused = |identity: OwnIdentity, report: Report| assert_eq!(report_fits(&report, &identity, "example.test", &verified()), Err(Fault::AddressUnfit), "{identity:?} {report:?}");
    refused(OwnIdentity { platform: core_pack_api::base::register::Name::new("phone"), ..me() }, report());
    refused(OwnIdentity { delegated: true, ..me() }, report());
    refused(OwnIdentity { address: "agent@other.test".into(), ..me() }, Report { address: "agent@other.test".into(), ..report() });
    let others = format!("{}@example.test", wire::derived_local_part(id("identity-2")));
    refused(OwnIdentity { address: others.clone(), ..me() }, Report { address: others, ..report() });
    refused(me(), Report { address: "someone@example.test".into(), ..report() });
    let spelt = Report { address: "Agent@Example.Test".into(), ..report() };
    assert_eq!(report_fits(&spelt, &me(), "example.test", &verified()), Ok(true), "one mailbox in two spellings");
}

/// MED 9, old `reputation.rs` 178-184: the evidence the report names must resolve to a record: none found, or a
/// record of another id, is refused (no bare flag).
#[test]
fn a_report_without_verified_evidence_is_refused() {
    use crate::report::{Told, report_fits};
    let none = Told { evidence_record: None, ..verified() };
    assert_eq!(report_fits(&report(), &me(), "example.test", &none), Err(Fault::NoEvidence));
    let another = Told { evidence_record: Some(id("another-record")), ..verified() };
    assert_eq!(report_fits(&report(), &me(), "example.test", &another), Err(Fault::NoEvidence));
}

/// Old `reputation.rs` 210-219: a report older than one already told is refused as stale; one as new is told.
#[test]
fn a_report_older_than_one_told_is_refused_as_stale() {
    let told = |at| crate::report::Told { newest: Some(Moment(at)), ..verified() };
    assert_eq!(crate::report::report_fits(&report(), &me(), "example.test", &told(10)), Err(Fault::Stale));
    assert_eq!(crate::report::report_fits(&report(), &me(), "example.test", &told(9)), Ok(true));
}

/// Old `reputation.rs` 236-240: a report of an erased observation is refused, never told again.
#[test]
fn a_report_of_an_erased_observation_is_refused() {
    let told = crate::report::Told { erased: true, ..verified() };
    assert_eq!(crate::report::report_fits(&report(), &me(), "example.test", &told), Err(Fault::Erased));
}

/// Old `reputation.rs` 241-245: an observation told before with other counts is refused as reused; the same report
/// handed in again tells nothing new.
#[test]
fn a_reused_observation_with_other_counts_is_refused_and_the_same_report_tells_nothing_new() {
    use crate::report::{Report, Told, report_fits};
    let other_counts = Told { same_key: Some(Report { bounces: 2, ..report() }), ..verified() };
    assert_eq!(report_fits(&report(), &me(), "example.test", &other_counts), Err(Fault::Reused));
    let same = Told { same_key: Some(report()), ..verified() };
    assert_eq!(report_fits(&report(), &me(), "example.test", &same), Ok(false));
}

/// LOW 21 of the reading: two observations of one identity have two keys, one observation of two identities has two
/// keys, and the same observation handed in twice has one.
#[test]
fn an_observation_key_is_one_per_identity_and_observation() {
    use crate::report::observation_key;
    let (me, other) = (id("identity-1"), id("identity-2"));
    assert_ne!(observation_key(me, "obs-1"), observation_key(me, "obs-2"));
    assert_ne!(observation_key(me, "obs-1"), observation_key(other, "obs-1"));
    assert_eq!(observation_key(me, "obs-1"), observation_key(me, &String::from("obs-1")));
}

/// The session of the server's shape (by the second reader's citation of its release 0.16.0
/// `crates/jmap/src/api/session.rs` 31-58, 92-115, not read by this run): the management capability only in the
/// signed-in account's `accountCapabilities` and in `primaryAccounts`; that account's id is `c7`, not `0`.
fn server_session_parts() -> (Value, Value, Value) {
    let caps = json!({"urn:ietf:params:jmap:core": {}, "urn:ietf:params:jmap:mail": {}, "urn:ietf:params:jmap:submission": {}});
    let accounts = json!({"c7": {"name": "admin", "isPersonal": true, "isReadOnly": false, "accountCapabilities": {"urn:ietf:params:jmap:mail": {}, "urn:ietf:params:jmap:submission": {}, "urn:stalwart:jmap": {}}}});
    let primary = json!({"urn:ietf:params:jmap:mail": "c7", "urn:ietf:params:jmap:submission": "c7", "urn:stalwart:jmap": "c7"});
    (caps, accounts, primary)
}

/// HIGH 1 and HIGH 2 of the third reading: the management capability is looked for on the signed-in account (no
/// top-level one is asked), and its account is the one every registry call names; a session that names no
/// management account for the login is `not_manager`, a session lacking a capability of the server `no_capability`.
#[test]
fn the_session_gives_the_management_account_of_the_signed_in_login() {
    let (caps, accounts, primary) = server_session_parts();
    let session = |caps: &Value, accounts: &Value, primary: &Value| wire::interface("mail.example.test", &ok(json!({"capabilities": caps, "accounts": accounts, "primaryAccounts": primary, "apiUrl": "/jmap/", "downloadUrl": "/d"})));
    assert_eq!(session(&caps, &accounts, &primary), Ok(wire::Interface { path: "/jmap".into(), account: "c7".into() }));
    let no_primary = json!({"urn:ietf:params:jmap:mail": "c7"});
    assert_eq!(session(&caps, &accounts, &no_primary), Err(Fault::NotManager), "no management account named for the login");
    let not_listed = json!({"c7": {"name": "admin", "accountCapabilities": {"urn:ietf:params:jmap:mail": {}}}});
    assert_eq!(session(&caps, &not_listed, &primary), Err(Fault::NotManager), "the named account lacks the capability");
    assert_eq!(session(&json!({"urn:ietf:params:jmap:core": {}}), &accounts, &primary), Err(Fault::NoCapability));
    // A registry call on an account the login is no member of answers `forbidden`: the login cannot manage accounts.
    let forbidden = ok(json!({"methodResponses": [["error", {"type": "forbidden"}, "mail"]]}));
    assert_eq!(wire::method_result(&forbidden, "x:Domain/query"), Err(Fault::NotManager));
}

/// MED 5 of the third reading: a page that may be cut short is no list: as long as the asked limit, as long as the
/// lower `limit` the server answers, or shorter than its `total`. An account page cut short is no "none".
#[test]
fn a_query_page_that_may_be_cut_short_is_no_list() {
    assert_eq!(wire::domain_ids(&json!({"ids": ["d1"]})), Ok(vec!["d1".to_string()]));
    assert_eq!(wire::domain_ids(&json!({"ids": ["d1", "d2"], "limit": 2})), Err(Fault::DomainUnfit), "the server clamped the page to 2");
    assert_eq!(wire::domain_ids(&json!({"ids": ["d1"], "total": 3})), Err(Fault::DomainUnfit));
    assert_eq!(wire::domain_ids(&json!({"ids": (0..16).map(|i| format!("d{i}")).collect::<Vec<_>>()})), Err(Fault::DomainUnfit));
    assert_eq!(wire::one_id(&json!({"ids": []})), Ok(None));
    assert_eq!(wire::one_id(&json!({"ids": [], "limit": 0})), Err(Fault::AccountUnfit), "an empty page of limit 0 says nothing");
    assert_eq!(wire::one_id(&json!({"ids": ["a1"], "limit": 1})), Err(Fault::AccountUnfit), "a second may stand past the page");
}

/// MED 5: with `nativemail.domain` set, the asked domain must be it and the list must hold it by name (another
/// eligible domain beside it is no bar); empty, the one eligible domain must be the asked one.
#[test]
fn the_bound_domain_is_read_back_by_name_and_another_asked_one_is_refused() {
    let ids = ["d1".to_string(), "d2".to_string()];
    let two = json!({"list": [{"id": "d1", "name": "example.test", "isEnabled": true}, {"id": "d2", "name": "other.example.test", "isEnabled": true}]});
    assert_eq!(wire::domain_fits(&two, &ids, "example.test", Some("example.test")), Ok("d1".into()));
    assert_eq!(wire::domain_fits(&two, &ids, "other.example.test", Some("example.test")), Err(Fault::DomainUnfit));
    assert_eq!(wire::domain_fits(&two, &ids, "example.test", None), Err(Fault::DomainUnfit), "two eligible and none bound");
    let gone = json!({"list": [{"id": "d2", "name": "other.example.test", "isEnabled": true}]});
    assert_eq!(wire::domain_fits(&gone, &ids, "example.test", Some("example.test")), Err(Fault::DomainUnfit));
    assert_eq!(wire::domain_fits(&two, &ids[..1], "example.test", Some("example.test")), Err(Fault::Unreadable), "an object not asked for");
}

/// Old `check_domain` and `mailbox`: every condition of the binding refuses on its own.
#[test]
fn the_domain_and_the_account_fit_only_as_the_old_driver_required() {
    let domain = |d: Value| wire::domain_fits(&json!({"list": [d]}), &["d1".to_string()], "example.test", None);
    assert_eq!(domain(json!({"id": "d1", "name": "example.test", "isEnabled": true})), Ok("d1".into()));
    for unfit in [json!({"id": "d1", "name": "other.test", "isEnabled": true}), json!({"id": "d1", "name": "example.test", "isEnabled": false}), json!({"id": "d1", "name": "example.test", "isEnabled": true, "catchAllAddress": "x@example.test"}), json!({"id": "d1", "name": "example.test", "isEnabled": true, "memberTenantId": "t"})] {
        assert_eq!(domain(unfit), Err(Fault::DomainUnfit));
    }
    let account = |a: Value| wire::account_fits(&json!({"list": [a]}), "a1", "agent", "d1");
    assert_eq!(account(json!({"id": "a1", "name": "agent", "domainId": "d1", "@type": "User"})), Ok(()));
    // MED 8 of the third reading: the object must carry the id asked for; none or another is refused.
    for unfit in [json!({"name": "agent", "domainId": "d1", "@type": "User"}), json!({"id": "a2", "name": "agent", "domainId": "d1", "@type": "User"}), json!({"id": "a1", "name": "other", "domainId": "d1", "@type": "User"}), json!({"id": "a1", "name": "agent", "domainId": "d2", "@type": "User"}), json!({"id": "a1", "name": "agent", "domainId": "d1", "@type": "Group"}), json!({"id": "a1", "name": "agent", "domainId": "d1", "@type": "User", "memberTenantId": "t"})] {
        assert_eq!(account(unfit), Err(Fault::AccountUnfit));
    }
    assert_eq!(wire::one_id(&json!({"ids": ["a", "b"]})), Err(Fault::AccountUnfit), "two accounts of one name are ambiguous");
    assert_eq!(wire::method_result(&FarAnswer { status: 503, ..Default::default() }, "x:Account/get"), Err(Fault::Unavailable));
    assert_eq!(wire::method_result(&FarAnswer { status: 429, ..Default::default() }, "x:Account/get"), Err(Fault::Unavailable));
    assert_eq!(wire::method_result(&FarAnswer { status: 403, ..Default::default() }, "x:Account/get"), Err(Fault::Refused));
    assert_eq!(wire::method_result(&ok(json!({"methodResponses": [["error", {"type": "unknownMethod"}, "mail"]]})), "x:Account/get"), Err(Fault::Refused));
}

/// CHOICE[nmail-2]: the four pace rows as values in the row form of `delivery.pace`; not brought, and no send is held
/// by them (sentence 3 is NOT PASSED).
#[test]
fn the_pace_rows_are_values_in_the_row_form_of_delivery_pace() {
    let rows = crate::declaration::pace_rows();
    let numbers: Vec<(String, i64)> = rows.iter().map(|row| match row {
        core_pack_api::decls::setting::Value::Map(map) => {
            let fields: Vec<&str> = map.keys().map(String::as_str).collect();
            assert_eq!(fields, ["gap", "period", "platform", "reason", "sends", "standing"]);
            let text = |k: &str| match &map[k] { core_pack_api::decls::setting::Value::Text(t) => t.clone(), other => panic!("{other:?}") };
            let int = |k: &str| match &map[k] { core_pack_api::decls::setting::Value::Int(n) => *n, other => panic!("{other:?}") };
            assert_eq!((text("platform").as_str(), int("period"), int("gap")), ("mail", 86_400, 0));
            (text("standing"), int("sends"))
        }
        other => panic!("{other:?}"),
    }).collect();
    assert_eq!(numbers, [("new".into(), 25), ("warming".into(), 100), ("constrained".into(), 50), ("degraded".into(), 10)]);
}

/// MED 5 of the reading: with `nativemail.domain` empty, a domain is taken only when the server's own list holds
/// exactly ONE eligible domain and it is the asked one (old `native_mail.rs` 432-442, `stalwart.rs` 202-209).
#[test]
fn a_domain_is_taken_only_when_it_is_the_servers_one_eligible_domain() {
    let fits = |list: Value| wire::domain_fits(&json!({ "list": list }), &["d1".to_string(), "d2".to_string()], "example.test", None);
    let mine = json!({"id": "d1", "name": "example.test", "isEnabled": true});
    let other = json!({"id": "d2", "name": "other.test", "isEnabled": true});
    let disabled = json!({"id": "d2", "name": "other.test", "isEnabled": false});
    assert_eq!(fits(json!([mine, disabled])), Ok("d1".into()), "one eligible of two: taken");
    assert_eq!(fits(json!([mine, other])), Err(Fault::DomainUnfit), "two eligible: the asked one is not the only one");
    assert_eq!(fits(json!([other])), Err(Fault::DomainUnfit), "the one eligible is another domain");
    let many: Vec<String> = (0..16).map(|n| format!("d{n}")).collect();
    assert_eq!(wire::domain_ids(&json!({ "ids": many })), Err(Fault::DomainUnfit), "a full page may hide another eligible domain");
    assert_eq!(wire::domain_ids(&json!({ "ids": ["d1", "d2"] })), Ok(vec!["d1".to_string(), "d2".to_string()]));
}

/// MED 19 of the reading: the old bound is the whole reference (512 bytes, old `native_mail.rs` 305-309) and no
/// control character in a binding (old `stalwart.rs` 87-90); an account id is not capped on its own.
#[test]
fn a_reference_is_at_most_512_bytes_with_no_control_character() {
    let long_id = "a".repeat(300);
    assert_eq!(wire::one_id(&json!({ "ids": [long_id] })), Ok(Some(long_id.clone())));
    assert!(crate::body::reference("mail.example.test", &long_id).is_ok());
    assert_eq!(crate::body::reference("mail.example.test", &"a".repeat(500)), Err(Fault::Unreadable));
    assert_eq!(crate::body::reference("mail.example.test", "a\n1"), Err(Fault::Unreadable));
}

/// HIGH 4 of the reading: a mailbox made has no way back today, so `provision` is declared one-way, of the class of
/// a request that leaves under a kept login (`outbound_send`), never the reversible work a standing Grant does unasked.
#[test]
fn provision_is_declared_one_way_and_not_reversible_work() {
    let d = crate::declaration();
    let provision = d.verbs.iter().find(|v| v.name == crate::entries::PROVISION).expect("provision");
    let want = core_pack_api::Access::Write { class: core_pack_api::decls::checkin::classes::OUTBOUND_SEND, undo: core_pack_api::Undo::OneWay };
    assert_eq!(provision.access, want);
}

/// The inherited no-blind-retry rule (FIX 4747 of the old send) for the make, on landing 70's
/// `Declaration::never_sent_again`: when nobody can tell what became of the make, the core sends it NOT again; the
/// outcome entry hears it as not confirmed (a doubt) and the offerer's `prove` reads the server back. Declared only:
/// no make sent twice is proved through the Gate.
#[test]
fn the_make_is_declared_never_sent_again() {
    assert_eq!(crate::declaration().never_sent_again, vec![(crate::server_port::PORT, crate::server_port::MAKE)]);
}

#[test]
fn the_declaration_fills_one_port_and_its_three_keys_are_risky_at_one_place() {
    let d = crate::declaration();
    assert_eq!(d.ports_filled, vec![port::PROVIDER]);
    let risky = core_pack_api::decls::setting::SetBy::Risky;
    assert_eq!(d.keys.iter().map(|k| (k.name.clone(), k.set_by)).collect::<Vec<_>>(), vec![(crate::keys::SERVER, risky), (crate::keys::DOMAIN, risky), (crate::keys::LOGIN, risky)]);
    assert!(d.keys.iter().all(|k| k.places == d.keys[0].places), "the domain and the login are offered at the place the server is read");
    // LOW of the third reading: the setup skill names the keys, the login's handle and a binding per sending entry.
    assert!(d.files.iter().any(|f| f.path == "skills/setup/SKILL.md"), "the setup skill is declared");
    let text = std::str::from_utf8(crate::declaration::SETUP_SKILL).unwrap();
    assert!(["nativemail.server", "nativemail.domain", "nativemail.login", "server_login", "nativemail.provision", "nativemail.prove"].iter().all(|n| text.contains(n)));
    // One kind: the row per make key (no address, no name); no job, no hook.
    assert!(d.kinds.iter().map(|k| k.name.clone()).eq([crate::kinds::MAKE]) && d.jobs.is_empty() && d.hooks.is_empty());
}

/// Old `split_email_address` and `normalize_domain`: the address reads as the old driver read it, so one mailbox
/// address in two spellings names one account (a second spelling never makes a second mailbox).
#[test]
fn the_address_reads_as_the_old_driver_read_it() {
    let me = id("identity-1");
    let parts = |address: &str| wire::mailbox_parts(address, me);
    let one = Ok(("agent".to_string(), "example.test".to_string()));
    assert_eq!((parts("Agent@Example.Test"), parts(" agent@example.test. ")), (one.clone(), one));
    let long = format!("{}@{}.test", "a".repeat(64), "b".repeat(185));
    for unfit in ["agent", "@example.test", "agent@", "a*b@example.test", "agent@-x.test", "agent@x-.test", "agent@x..test", "a@b@example.test", &long] {
        assert_eq!(parts(unfit), Err(Fault::AddressUnfit), "{unfit}");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 eb51bf174b3fcdbf6cea698d96736c7e2018669eb36386ce610ab268e4ab1e52");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
