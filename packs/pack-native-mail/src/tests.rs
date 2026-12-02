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
    assert_eq!(enc(&Provisioned::Unknown), vec![2]);
    assert_eq!(enc(&Provisioned::Failed { reason: "x".into() }), vec![3, 1, b'x']);
    // NAMES-GAP[channel-identity]: `reference` last, as the lead ordered it into the names of `identity`.
    let prove = ProveRequest { key: k, identity: i, platform: PLATFORM_EMAIL, address: "agent@example.test".into(), reference: vec![9] };
    assert_eq!(enc(&prove), [enc(&k), enc(&i), email.clone(), address.clone(), vec![1, 9]].concat());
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
/// broker places the key is not proved here (sentence 7: G19, G27).
#[test]
fn the_make_frame_is_the_old_drivers_body_and_names_the_login_only_by_its_handle() {
    let (method, args) = wire::account_make("agent", "d1");
    let frame = wire::call("mail.example.test", "/jmap/", method, args);
    let old = r#"{"methodCalls":[["x:Account/set",{"accountId":"0","create":{"mailbox":{"@type":"User","domainId":"d1","name":"agent"}}},"mail"]],"using":["urn:ietf:params:jmap:core","urn:ietf:params:jmap:mail","urn:ietf:params:jmap:submission","urn:stalwart:jmap"]}"#;
    assert_eq!(String::from_utf8(frame.body.clone()).unwrap(), old);
    assert_eq!((frame.method.as_str(), frame.path.as_str(), frame.host.as_str()), ("POST", "/jmap/", "mail.example.test"));
    assert!(frame.headers.iter().all(|(name, _)| !name.eq_ignore_ascii_case("authorization")));
    let login = frame.login.expect("the server's kept login, by its handle");
    assert_eq!((login.login, login.destination.host.as_str(), login.destination.subdomains), (crate::server_login("mail.example.test"), "mail.example.test", false));
}

proptest! {
    /// No request this wire builds carries a `destroy` or an `update`, and none is a `DELETE`: the frames only.
    #[test]
    fn no_request_this_wire_builds_destroys_or_updates(name in "[a-z0-9._-]{1,20}", ident in "[a-zA-Z0-9]{1,20}", domain in "[a-z]{1,10}\\.test") {
        let built = [wire::domain_query(&domain), wire::domain_get(&ident), wire::account_query(&name, &ident), wire::account_get(&ident), wire::account_make(&name, &ident)];
        for (method, args) in built {
            prop_assert!(args.get("destroy").is_none() && args.get("update").is_none());
            let frame = wire::call("mail.example.test", "/jmap/", method, args);
            prop_assert_eq!(frame.method.as_str(), "POST");
            prop_assert!(!String::from_utf8(frame.body).unwrap().contains("\"destroy\""));
        }
        let session = wire::session("mail.example.test");
        prop_assert_eq!(session.method.as_str(), "GET");
    }

    /// The interface's address is taken from the session only on the server's own origin (old `require_same_origin`).
    #[test]
    fn the_api_address_is_kept_only_on_the_same_origin(other in "[a-z]{1,12}\\.(test|example)", path in "/[a-z]{1,8}/") {
        let caps = json!({"urn:ietf:params:jmap:core": {}, "urn:ietf:params:jmap:mail": {}, "urn:ietf:params:jmap:submission": {}, "urn:stalwart:jmap": {}});
        let session = |api: String| ok(json!({"capabilities": caps, "apiUrl": api, "downloadUrl": "/d"}));
        prop_assert_eq!(wire::api_path("mail.example.test", &session(format!("https://mail.example.test{path}"))), Ok(path.clone()));
        prop_assert_eq!(wire::api_path("mail.example.test", &session(path.clone())), Ok(path.clone()));
        prop_assume!(other != "mail.example.test");
        prop_assert_eq!(wire::api_path("mail.example.test", &session(format!("https://{other}{path}"))), Err(Fault::OtherOrigin));
        prop_assert_eq!(wire::api_path("mail.example.test", &session(format!("https://u@mail.example.test{path}"))), Err(Fault::OtherOrigin));
        prop_assert_eq!(wire::api_path("mail.example.test", &session(format!("http://mail.example.test{path}"))), Err(Fault::OtherOrigin));
        prop_assert_eq!(wire::api_path("mail.example.test", &session(format!("//{other}{path}"))), Err(Fault::OtherOrigin));
        // Joined by the URL library as the old `session_url.join` did: the default port, a host in capitals and a
        // relative path are the same origin; another port, a query or a fragment are not kept.
        prop_assert_eq!(wire::api_path("mail.example.test", &session(format!("https://MAIL.example.test:443{path}"))), Ok(path.clone()));
        prop_assert_eq!(wire::api_path("mail.example.test", &session(format!("..{path}"))), Ok(path.clone()));
        prop_assert_eq!(wire::api_path("mail.example.test", &session(format!("https://mail.example.test:8443{path}"))), Err(Fault::OtherOrigin));
        prop_assert_eq!(wire::api_path("mail.example.test", &session(format!("{path}?x=1"))), Err(Fault::OtherOrigin));
        // Old `connect`: a session with no download address is refused.
        prop_assert_eq!(wire::api_path("mail.example.test", &ok(json!({"capabilities": caps, "apiUrl": path}))), Err(Fault::Unreadable));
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

    /// HIGH 3 of the reading: the make declares no look-up, and whatever far answer is handed to the body, it cannot
    /// tell (never "taken", never "not there").
    #[test]
    fn the_make_declares_no_look_up_and_no_answer_is_read_as_one(ids in proptest::collection::vec("[a-z0-9]{1,6}", 0..3), status in 200u16..600) {
        let made = crate::declaration().ports_offered.iter().flat_map(|p| p.operations.iter()).filter(|op| op.name == server_port::MAKE).map(|op| op.look_up).collect::<Vec<_>>();
        prop_assert_eq!(made, vec![false]);
        let answer = FarAnswer { status, body: json!({"methodResponses": [["x:Account/query", {"ids": ids}, "mail"]]}).to_string().into_bytes(), ..Default::default() };
        prop_assert_eq!(crate::body().read_look_up(&server_port::MAKE, &answer), LookUpVerdict::CannotTell);
    }
}

/// Old `stalwart/reputation.rs`: a report is told only whole and of the identity's own mailbox; each rule refuses on
/// its own, and one observation handed in twice has one key.
#[test]
fn a_report_of_the_server_meets_the_old_rules_before_it_is_told() {
    use crate::report::{Report, observation_key, report_fits};
    let me = id("identity-1");
    let fit = Report { observation: "obs-1".into(), address: "agent@example.test".into(), delivered: 10, bounces: 1, complaints: 2, replies: 3, out_of_office: 1, at: Moment(9) };
    assert_eq!(report_fits(&fit, me), Ok(()));
    let unfit = [
        Report { observation: " ".into(), ..fit.clone() },
        Report { observation: "o".repeat(257), ..fit.clone() },
        Report { delivered: 0, bounces: 0, complaints: 0, replies: 0, out_of_office: 0, ..fit.clone() },
        Report { complaints: 11, ..fit.clone() },
        Report { replies: 10, out_of_office: 1, ..fit.clone() },
    ];
    for report in unfit {
        assert_eq!(report_fits(&report, me), Err(Fault::Unreadable), "{report:?}");
    }
    let others = Report { address: format!("{}@example.test", wire::derived_local_part(id("identity-2"))), ..fit.clone() };
    assert_eq!(report_fits(&others, me), Err(Fault::AddressUnfit), "a report of another identity's mailbox");
    assert_eq!(observation_key(me, "obs-1"), observation_key(me, "obs-1"));
    assert_ne!(observation_key(me, "obs-1"), observation_key(id("identity-2"), "obs-1"));
}

/// Old `check_domain` and `mailbox`: every condition of the binding refuses on its own.
#[test]
fn the_domain_and_the_account_fit_only_as_the_old_driver_required() {
    let domain = |d: Value| wire::domain_fits(&json!({"list": [d]}), "example.test");
    assert_eq!(domain(json!({"name": "example.test", "isEnabled": true})), Ok(()));
    for unfit in [json!({"name": "other.test", "isEnabled": true}), json!({"name": "example.test", "isEnabled": false}), json!({"name": "example.test", "isEnabled": true, "catchAllAddress": "x@example.test"}), json!({"name": "example.test", "isEnabled": true, "memberTenantId": "t"})] {
        assert_eq!(domain(unfit), Err(Fault::DomainUnfit));
    }
    let account = |a: Value| wire::account_fits(&json!({"list": [a]}), "agent", "d1");
    assert_eq!(account(json!({"name": "agent", "domainId": "d1", "@type": "User"})), Ok(()));
    for unfit in [json!({"name": "other", "domainId": "d1", "@type": "User"}), json!({"name": "agent", "domainId": "d2", "@type": "User"}), json!({"name": "agent", "domainId": "d1", "@type": "Group"}), json!({"name": "agent", "domainId": "d1", "@type": "User", "memberTenantId": "t"})] {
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

#[test]
fn the_declaration_fills_one_port_and_its_one_key_is_risky() {
    let d = crate::declaration();
    assert_eq!(d.ports_filled, vec![port::PROVIDER]);
    assert_eq!(d.keys.iter().map(|k| (k.name.clone(), k.set_by)).collect::<Vec<_>>(), vec![(crate::keys::SERVER, core_pack_api::decls::setting::SetBy::Risky)]);
    assert!(d.kinds.is_empty() && d.jobs.is_empty() && d.hooks.is_empty());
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
