//! The pure parts: the forms of the port byte for byte, the wire's requests and the reading of its answers, the
//! ported rules as properties, and the pace table.

use crate::forms::*;
use crate::wire::{self, Fault};
use crate::{NativeMail, server_port};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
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
    assert_eq!(enc(&Provisioned::Held { login: None }), vec![0, 0]);
    assert_eq!(enc(&Provisioned::Unknown), vec![2]);
    assert_eq!(enc(&Provisioned::Failed { reason: "x".into() }), vec![3, 1, b'x']);
    let prove = ProveRequest { key: k, identity: i, platform: PLATFORM_EMAIL, address: "agent@example.test".into() };
    assert_eq!(enc(&prove), [enc(&k), enc(&i), email.clone(), address.clone()].concat());
    assert_eq!(enc(&Proved::CannotTell), vec![2]);
    assert_eq!(enc(&Proved::NotHeld), vec![1]);
    let release = ReleaseRequest { key: k, identity: i, platform: PLATFORM_EMAIL, address: "agent@example.test".into(), hold_until: Some(Moment(5)) };
    assert_eq!(enc(&release), [enc(&k), enc(&i), email.clone(), address.clone(), vec![1, 5]].concat());
    assert_eq!(enc(&Released::Leaving), vec![1]);
    let signals = SignalsRequest { identity: i, platform: PLATFORM_EMAIL, address: "agent@example.test".into(), since: None };
    assert_eq!(enc(&signals), [enc(&i), email, address, vec![0]].concat());
    let seen = SignalsSeen { signals: vec![SignalIn { sort: SignalSort::Bounce, id: "r".into(), at: Moment(7) }] };
    assert_eq!(enc(&seen), vec![1, 1, 1, b'r', 7]);
}

/// The make, byte for byte as the old driver's `raw_call` sent it (`reqwest`'s `.json` writes `serde_json`'s
/// bytes); the server's key is in no body: the frame names the handle of the kept login only.
#[test]
fn the_make_is_the_old_drivers_request_and_carries_no_key() {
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
    /// Sentence 7, data with no copy: no request this wire can build deletes (no `DELETE`, no `destroy`).
    #[test]
    fn sentence_7_no_code_builds_a_request_that_deletes(name in "[a-z0-9._-]{1,20}", ident in "[a-zA-Z0-9]{1,20}", domain in "[a-z]{1,10}\\.test") {
        let built = [wire::domain_query(&domain), wire::domain_get(&ident), wire::account_query(&name, &ident), wire::account_get(&ident), wire::account_make(&name, &ident), wire::account_close(&ident)];
        for (method, args) in built {
            prop_assert!(wire::METHODS.contains(&method));
            prop_assert!(args.get("destroy").is_none());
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
        // Old `connect`: a session with no download address is refused.
        prop_assert_eq!(wire::api_path("mail.example.test", &ok(json!({"capabilities": caps, "apiUrl": path}))), Err(Fault::Unreadable));
    }

    /// Old `mailbox_local_part`: a derived `mail-<id>` local part must name the identity itself.
    #[test]
    fn a_derived_mailbox_names_its_own_identity_only(a in "[a-z]{1,8}", b in "[a-z]{1,8}") {
        prop_assume!(a != b);
        let (mine, other) = (id(&a), id(&b));
        let address = format!("mail-{}@Example.Test", mine.to_hex());
        prop_assert_eq!(wire::mailbox_parts(&address, other), Err(Fault::AddressUnfit));
        // An id of the new core is 66 hex digits: `mail-<id>` is 71 bytes, over the 64 of a local part (RFC 5321,
        // 4.5.3.1.1), so the derived form is refused for its own identity too (LEAD.md, NMAIL-F1).
        prop_assert_eq!(wire::mailbox_parts(&address, mine), Err(Fault::AddressUnfit));
        prop_assert_eq!(wire::mailbox_parts(&format!("{a}.{b}@Example.Test"), mine), Ok((format!("{a}.{b}"), "example.test".to_string())));
    }

    /// FIX 4747 as the look-up reads it: one account read back is "taken"; an empty or unreadable answer is never
    /// "not there" (the Gate would make a second mailbox).
    #[test]
    fn a_lost_make_is_never_read_as_not_there(ids in proptest::collection::vec("[a-z0-9]{1,6}", 0..3), status in 200u16..600) {
        let answer = FarAnswer { status, body: json!({"methodResponses": [["x:Account/query", {"ids": ids}, "mail"]]}).to_string().into_bytes(), ..Default::default() };
        let verdict = crate::body().read_look_up(&server_port::MAKE, &answer);
        prop_assert!(verdict != LookUpVerdict::NotThere);
        let taken = matches!(verdict, LookUpVerdict::Taken(_));
        prop_assert_eq!(taken, (200..300).contains(&status) && ids.len() == 1);
    }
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

/// CHOICE[nmail-2]: the four pace rows, in exactly the row form of `delivery.pace`; not brought (the brief's NEW need).
#[test]
fn the_pace_rows_are_in_the_form_of_delivery_pace() {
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
fn the_declaration_fills_one_port_and_declares_one_risky_key() {
    let d = crate::declaration();
    assert_eq!(d.ports_filled, vec![port::PROVIDER]);
    assert_eq!(d.keys.len(), 1);
    assert!(d.kinds.is_empty() && d.jobs.is_empty() && d.hooks.is_empty());
    assert_eq!(d.pin(), crate::declaration().pin());
    let _: &NativeMail = &crate::body();
    let _ = Name::new("x");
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
