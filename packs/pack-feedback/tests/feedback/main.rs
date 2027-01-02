//! Gate + `host-node` `HttpPort` + mock HTTP server integration tests for `pack-feedback`.

use core_gate::core_body::part_a::setting::SET;
use core_gate::types::{CallAnswer, CallId, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::scope::Place;
use pack_feedback::check::GLOBAL_SCHEMA;
use pack_feedback::forms::{
    FeedbackDetail, FeedbackScope, GlobalArgs, GlobalSent, ListArgs, ListPage, LocalArgs,
    LocalFiled, ReadArgs,
};
use pack_feedback::{keys, verbs, words};
use proofs_host::{
    Answer, Build, LetIn, Reply, Route, Seen, Service, Vault, decode, done, refused,
};
use serde_json::Value as JsonValue;
use std::collections::BTreeSet;

fn frame_of<T: serde::Serialize>(args: &T) -> core_pack_api::ActInput {
    core_pack_api::ActInput {
        args: postcard::to_allocvec(args).expect("args encode"),
        ..core_pack_api::ActInput::default()
    }
}

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("feedback.tests"), &[tag.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn elsewhere() -> Place {
    Place::whole_world(id("elsewhere"))
}

fn power_global() -> Name {
    Name::new("feedback.power.global")
}

fn mock_feedback_server() -> Service {
    Service::start(vec![Route::new("POST", "/feedback", move |_| {
        Answer::new(200, r#"{"accepted":true}"#.to_owned())
    })])
}

fn open_vault(routes: &[(&str, &Service)]) -> Vault {
    let decl = pack_feedback::declaration();
    let mut build = Build::default().with_pack(decl.clone(), pack_feedback::body());
    for &(host, service) in routes {
        build = build.reaching(host, service);
    }
    let mut vault = Vault::open(build);
    vault.install(&decl);
    // Allow immediate re-asking in tests that send multiple held calls in sequence.
    let zero_reask = vault.set(
        None,
        Name::new("checkin.opening_reask_ms"),
        SettingValue::Int(0),
    );
    vault.done_or_confirmed(zero_reask, &SET);
    vault
}

fn let_in_delegate(vault: &mut Vault, label: &str) -> LetIn {
    let person = vault.let_in(label, None);
    vault.give(
        Holder::person(person.person),
        Some(roles::DELEGATE),
        &[],
        Reach::Vault,
    );
    person
}

fn final_receipt_for(receipts: &[Receipt], call: CallId) -> Option<&Receipt> {
    receipts
        .iter()
        .rev()
        .find(|r| r.call == call && r.end != ReceiptEnd::Held)
}

fn assert_bytes_contain_none(haystack: &[u8], forbidden: &[&str], label: &str) {
    let lossy = String::from_utf8_lossy(haystack);
    for needle in forbidden {
        assert!(
            !needle.is_empty() && !lossy.contains(needle),
            "{label} leaked forbidden substring {needle:?} in {lossy:?}"
        );
    }
}

fn assert_anonymous_wire_request(
    req: &Seen,
    expected_host: &str,
    expected_act: Id,
    identity_ids: &[&str],
) {
    assert_eq!(req.method, "POST");
    assert_eq!(req.path, "/feedback");
    assert_eq!(req.header("host"), Some(expected_host));
    assert_eq!(req.header("content-type"), Some("application/json"));
    assert_eq!(req.header("accept"), Some("application/json"));
    assert!(
        req.header("authorization").is_none(),
        "no Authorization header: {:?}",
        req.headers
    );
    assert!(
        req.header("cookie").is_none(),
        "no Cookie header: {:?}",
        req.headers
    );

    // Pack-supplied headers are ONLY `content-type` and `accept`, plus `host-node`'s
    // standard HTTP/1.1 transport headers (`host`, `content-length`, `connection`, `idempotency-key`).
    let header_names: BTreeSet<String> = req
        .headers
        .iter()
        .map(|(k, _)| k.to_ascii_lowercase())
        .collect();
    assert_eq!(
        header_names,
        BTreeSet::from([
            "accept".to_owned(),
            "connection".to_owned(),
            "content-length".to_owned(),
            "content-type".to_owned(),
            "host".to_owned(),
            "idempotency-key".to_owned(),
        ]),
        "unexpected wire headers: {:?}",
        req.headers
    );

    let act_hex = expected_act.to_hex();
    assert_eq!(req.header("idempotency-key"), Some(act_hex.as_str()));
    for (name, value) in &req.headers {
        assert_bytes_contain_none(
            value.as_bytes(),
            identity_ids,
            &format!("wire header {name}"),
        );
        if !name.eq_ignore_ascii_case("idempotency-key") {
            assert_bytes_contain_none(
                value.as_bytes(),
                &[act_hex.as_str()],
                &format!("non-transport wire header {name}"),
            );
        }
    }

    let mut body_forbidden: Vec<&str> = identity_ids.to_vec();
    body_forbidden.push(act_hex.as_str());
    assert_bytes_contain_none(&req.body, &body_forbidden, "outbound HTTP JSON body");
}

#[test]
fn resident_local_feedback_list_read_idempotency_and_place_isolation() {
    let mut vault = open_vault(&[]);
    let resident = vault.let_in("resident-local", None);
    let resident_grant = vault.grant(
        Holder::person(resident.person),
        Some(roles::DELEGATE),
        &[],
        Reach::Vault,
    );

    // Resident (`roles::DELEGATE`) immediately files local feedback with no extra grants.
    let first_args = LocalArgs {
        category: "bug".into(),
        title: "SecretLocalTitleOne".into(),
        body: "SecretLocalBodyAlpha".into(),
        tags: vec!["ui".into(), "SecretLocalTagOne".into()],
        context: Some("SecretLocalContextOne".into()),
        origin: Some("origin-alpha".into()),
    };
    let (raw_out1, receipt1) = done(
        vault.call_as(&resident.key, verbs::LOCAL, &first_args, home()),
        &verbs::LOCAL,
    );
    assert_eq!(receipt1.end, ReceiptEnd::Applied);
    assert_bytes_contain_none(
        &raw_out1,
        &[
            "SecretLocalTitleOne",
            "SecretLocalBodyAlpha",
            "SecretLocalTagOne",
            "SecretLocalContextOne",
        ],
        "feedback.local write answer",
    );
    let filed1: LocalFiled = decode(&raw_out1);

    // Idempotent on `origin` at the same place: returns existing `{ item, created_at }`, no duplicate.
    let dup_args = LocalArgs {
        title: "ShouldNotOverwrite".into(),
        ..first_args.clone()
    };
    let (raw_dup, _) = done(
        vault.call_as(&resident.key, verbs::LOCAL, &dup_args, home()),
        &verbs::LOCAL,
    );
    let dup_filed: LocalFiled = decode(&raw_dup);
    assert_eq!(dup_filed, filed1);

    // File two more items at `home()` with later timestamps so newest-first ordering is deterministic.
    vault.tick_after(50);
    let (raw_out2, _) = done(
        vault.call_as(
            &resident.key,
            verbs::LOCAL,
            &LocalArgs {
                category: "idea".into(),
                title: "SecondLocalIdea".into(),
                body: "Body two".into(),
                tags: vec!["ux".into()],
                context: None,
                origin: None,
            },
            home(),
        ),
        &verbs::LOCAL,
    );
    let filed2: LocalFiled = decode(&raw_out2);

    vault.tick_after(50);
    let (raw_out3, _) = done(
        vault.call_as(
            &resident.key,
            verbs::LOCAL,
            &LocalArgs {
                category: "bug".into(),
                title: "ThirdLocalBug".into(),
                body: "Body three".into(),
                tags: vec!["crash".into()],
                context: None,
                origin: Some("origin-gamma".into()),
            },
            home(),
        ),
        &verbs::LOCAL,
    );
    let filed3: LocalFiled = decode(&raw_out3);

    // File an item in a disjoint place with the SAME origin as item 1: must be separate & isolated.
    vault.tick_after(50);
    let (raw_away, _) = done(
        vault.call_as(
            &resident.key,
            verbs::LOCAL,
            &LocalArgs {
                category: "bug".into(),
                title: "AwayPlaceTitle".into(),
                body: "AwayPlaceBody".into(),
                tags: vec!["away".into()],
                context: None,
                origin: Some("origin-alpha".into()),
            },
            elsewhere(),
        ),
        &verbs::LOCAL,
    );
    let filed_away: LocalFiled = decode(&raw_away);
    assert_ne!(filed_away.item, filed1.item);

    // Paginated listing at `home()` with `limit: 2`: deterministic newest-first, exact 3 items.
    let page1: ListPage = vault.done_by(
        Some(resident.key),
        verbs::LIST,
        &ListArgs {
            scope: Some(FeedbackScope::Local),
            category: None,
            limit: Some(2),
            after: None,
        },
        home(),
    );
    assert_eq!(page1.items.len(), 2);
    assert_eq!(page1.items[0].item, filed3.item);
    assert_eq!(page1.items[1].item, filed2.item);
    assert!(page1.next.is_some());

    let page2: ListPage = vault.done_by(
        Some(resident.key),
        verbs::LIST,
        &ListArgs {
            scope: Some(FeedbackScope::Local),
            category: None,
            limit: Some(2),
            after: page1.next.clone(),
        },
        home(),
    );
    assert_eq!(page2.items.len(), 1);
    assert_eq!(page2.items[0].item, filed1.item);
    assert_eq!(page2.next, None);

    // Category filter & empty Global scope filter.
    let bugs: ListPage = vault.done_by(
        Some(resident.key),
        verbs::LIST,
        &ListArgs {
            scope: Some(FeedbackScope::All),
            category: Some("bug".into()),
            limit: None,
            after: None,
        },
        home(),
    );
    let bug_ids: Vec<Id> = bugs.items.iter().map(|i| i.item).collect();
    assert_eq!(bug_ids, vec![filed3.item, filed1.item]);

    let globals: ListPage = vault.done_by(
        Some(resident.key),
        verbs::LIST,
        &ListArgs {
            scope: Some(FeedbackScope::Global),
            category: None,
            limit: None,
            after: None,
        },
        home(),
    );
    assert!(globals.items.is_empty());

    // `feedback.read` returns full local item & text document inside `home()`.
    let detail: FeedbackDetail = vault.done_by(
        Some(resident.key),
        verbs::READ,
        &ReadArgs { item: filed1.item },
        home(),
    );
    assert_eq!(detail.scope, FeedbackScope::Local);
    assert_eq!(detail.category, "bug");
    assert_eq!(detail.title, "SecretLocalTitleOne");
    assert_eq!(detail.body.as_deref(), Some("SecretLocalBodyAlpha"));
    assert_eq!(detail.tags, vec!["ui", "SecretLocalTagOne"]);
    assert_eq!(detail.context.as_deref(), Some("SecretLocalContextOne"));
    assert_eq!(detail.origin.as_deref(), Some("origin-alpha"));
    assert_eq!(detail.place, home());

    // Disjoint place isolation: reading `filed_away` from `home()` refuses `feedback.not_found`.
    let out_of_place = refused(vault.call_as(
        &resident.key,
        verbs::READ,
        &ReadArgs {
            item: filed_away.item,
        },
        home(),
    ));
    assert_eq!(out_of_place.word, words::NOT_FOUND);

    // Grant revocation: taking back the resident's role grant removes local feedback powers.
    vault.take_back(resident_grant);
    let revoked_local = vault.call_as(
        &resident.key,
        verbs::LOCAL,
        &LocalArgs {
            category: "bug".into(),
            title: "AfterRevoke".into(),
            body: "Should not file directly".into(),
            tags: vec![],
            context: None,
            origin: None,
        },
        home(),
    );
    assert!(
        matches!(
            revoked_local,
            CallAnswer::Refused { .. } | CallAnswer::Held { .. }
        ),
        "revoked resident must not file local feedback directly: {revoked_local:?}"
    );
    let revoked_read = refused(vault.call_as(
        &resident.key,
        verbs::READ,
        &ReadArgs { item: filed1.item },
        home(),
    ));
    assert_ne!(revoked_read.word, words::NOT_FOUND);

    // Retained write-answer tables never hold user-authored words.
    for secret in [
        "SecretLocalTitleOne",
        "SecretLocalBodyAlpha",
        "SecretLocalContextOne",
    ] {
        let tables = vault.tables_holding(secret.as_bytes());
        assert!(
            !tables.iter().any(|t| t.starts_with("gate.kept")),
            "retained write answer table leaked {secret:?}: {tables:?}"
        );
    }
}

#[test]
fn global_feedback_checkin_deny_approve_once_approve_always_grant_and_zero_leak() {
    let service = mock_feedback_server();
    let mut vault = open_vault(&[("oneiron.dev", &service)]);
    let resident = let_in_delegate(&mut vault, "resident-global");
    let owner_id = vault.owner_person().0;
    let resident_id = resident.person.0;
    let vault_id = vault.host().gate().standing().vault.expect("vault id").0;
    let machine_id = vault.host().gate().machine();
    let identity_hex = [
        owner_id.to_hex(),
        resident_id.to_hex(),
        vault_id.to_hex(),
        machine_id.to_hex(),
        home().world.to_hex(),
    ];
    let identity_refs: Vec<&str> = identity_hex.iter().map(String::as_str).collect();

    let deny_args = GlobalArgs {
        category: "bug".into(),
        title: "DeniedGlobalTitle".into(),
        body: "DeniedGlobalBody".into(),
        tags: vec!["deny".into()],
        client_version: None,
    };

    // 1. Default resident WITHOUT `feedback.power.global` is HELD in native Check-In, 0 HTTP sent.
    let CallAnswer::Held {
        receipt: deny_receipt,
        ..
    } = vault.call_as(&resident.key, verbs::GLOBAL, &deny_args, home())
    else {
        panic!("expected feedback.global without grant to park in native Check-In");
    };
    assert_eq!(deny_receipt.end, ReceiptEnd::Held);
    assert!(
        service.seen().is_empty(),
        "zero HTTP requests before approval"
    );

    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1);
    let deny_ask = &asks[0];
    assert_eq!(deny_ask.verb, Some(verbs::GLOBAL));
    assert!(deny_ask.risky);
    let preview = deny_ask.opening.as_ref().expect("missing-power preview");
    assert_eq!(preview.grant_terms.power, Some(power_global()));
    let target = preview.target.as_ref().expect("frozen target call");
    assert_eq!(target.verb, verbs::GLOBAL);
    assert_eq!(
        target.args_len,
        postcard::to_allocvec(&deny_args).unwrap().len() as u64
    );

    // 2. Owner `Deny` settles the ask with zero HTTP requests sent.
    done(
        vault.answer_ask_with(deny_ask, Reply::Deny),
        &Name::new("checkin.answer"),
    );
    vault.ticks(8);
    assert!(vault.open_asks().is_empty());
    assert!(service.seen().is_empty(), "zero HTTP requests after Deny");

    // 3. Owner `ApproveOnce` commits `GlobalSent`, writes `feedback.global_sent`, and drains
    //    via `HttpPort` to deliver 1 exact anonymous `POST /feedback` to the mock server.
    let once_args = GlobalArgs {
        category: "feature".into(),
        title: "SecretGlobalTitleOnce".into(),
        body: "SecretGlobalBodyOnce".into(),
        tags: vec!["anon".into(), "SecretGlobalTagOnce".into()],
        client_version: Some("0.1.0-rc1".into()),
    };
    let once_call_id = CallId(id("once-call"));
    let CallAnswer::Held {
        receipt: once_receipt,
        ..
    } = vault.call_with_id(
        Some(resident.key),
        once_call_id,
        verbs::GLOBAL,
        frame_of(&once_args),
        home(),
    )
    else {
        panic!("expected feedback.global to park in native Check-In before ApproveOnce");
    };
    assert_eq!(once_receipt.end, ReceiptEnd::Held);
    assert!(service.seen().is_empty());

    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1);
    done(
        vault.answer_ask_with(&asks[0], Reply::ApproveOnce),
        &Name::new("checkin.answer"),
    );
    let once_receipts = vault.ticks(12);
    assert!(
        once_receipts.iter().any(|r| r.call == once_call_id
            && r.end == ReceiptEnd::IntentWritten
            && r.word.is_none()),
        "ApproveOnce must journal the outside send in one Gate commit: {once_receipts:?}"
    );
    let ended_once = final_receipt_for(&once_receipts, once_call_id)
        .expect("ApproveOnce call should drain via HttpPort");
    assert_eq!(
        (ended_once.end, ended_once.word.clone()),
        (ReceiptEnd::OutcomeRecorded, None),
        "ApproveOnce global send must drain cleanly: {ended_once:?}"
    );

    // Inspect raw HTTP request on mock server: strict zero-leak proof.
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "expected exactly 1 HTTP request: {seen:?}");
    let req = &seen[0];
    assert_anonymous_wire_request(req, "oneiron.dev", once_call_id.0, &identity_refs);

    let json_body: JsonValue =
        serde_json::from_slice(&req.body).expect("outbound body must be valid JSON");
    let body_keys: BTreeSet<&str> = json_body
        .as_object()
        .expect("JSON object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        body_keys,
        BTreeSet::from([
            "schema",
            "category",
            "title",
            "body",
            "tags",
            "client_version",
        ])
    );
    assert_eq!(json_body["schema"], GLOBAL_SCHEMA);
    assert_eq!(json_body["category"], "feature");
    assert_eq!(json_body["title"], "SecretGlobalTitleOnce");
    assert_eq!(json_body["body"], "SecretGlobalBodyOnce");
    assert_eq!(
        json_body["tags"],
        serde_json::json!(["anon", "SecretGlobalTagOnce"])
    );
    assert_eq!(json_body["client_version"], "0.1.0-rc1");

    // Verify `feedback.global_sent` audit row recorded & readable, and retained write answer has zero user words.
    let global_list: ListPage = vault.done_by(
        Some(resident.key),
        verbs::LIST,
        &ListArgs {
            scope: Some(FeedbackScope::Global),
            category: None,
            limit: None,
            after: None,
        },
        home(),
    );
    assert_eq!(global_list.items.len(), 1);
    assert_eq!(global_list.items[0].item, once_call_id.0);
    assert_eq!(global_list.items[0].queued, Some(true));
    assert_eq!(global_list.items[0].request_number, Some(0));

    let global_detail: FeedbackDetail = vault.done_by(
        Some(resident.key),
        verbs::READ,
        &ReadArgs {
            item: global_list.items[0].item,
        },
        home(),
    );
    assert_eq!(global_detail.scope, FeedbackScope::Global);
    assert_eq!(global_detail.host.as_deref(), Some("oneiron.dev"));
    assert_eq!(global_detail.queued, Some(true));
    assert_eq!(global_detail.request_number, Some(0));
    assert_eq!(global_detail.client_version.as_deref(), Some("0.1.0-rc1"));

    // 4. Second `feedback.global` call by same resident STILL parks a missing-power Check-In (no standing grant).
    let second_args = GlobalArgs {
        category: "bug".into(),
        title: "SecondGlobalAfterOnce".into(),
        body: "Still requires approval".into(),
        tags: vec![],
        client_version: None,
    };
    let second_call_id = CallId(id("second-call"));
    let CallAnswer::Held {
        receipt: second_receipt,
        ..
    } = vault.call_with_id(
        Some(resident.key),
        second_call_id,
        verbs::GLOBAL,
        frame_of(&second_args),
        home(),
    )
    else {
        panic!("second feedback.global after ApproveOnce must still park in Check-In");
    };
    assert_eq!(second_receipt.end, ReceiptEnd::Held);
    assert_eq!(service.seen().len(), 1);
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1);
    assert_eq!(
        asks[0]
            .opening
            .as_ref()
            .and_then(|p| p.grant_terms.power.clone()),
        Some(power_global())
    );

    // 5. Owner `ApproveAlways` grants standing `feedback.power.global` and completes the call.
    done(
        vault.answer_ask_with(&asks[0], Reply::ApproveAlways),
        &Name::new("checkin.answer"),
    );
    let always_receipts = vault.ticks(12);
    let ended_always = final_receipt_for(&always_receipts, second_call_id)
        .expect("ApproveAlways call should complete");
    assert_eq!(
        (ended_always.end, ended_always.word.clone()),
        (ReceiptEnd::OutcomeRecorded, None)
    );
    assert_eq!(service.seen().len(), 2);

    // Standing `feedback.power.global` is now held, while `classes::OUTBOUND_SEND` still
    // defaults to `Mode::AlwaysAsk` for `DELEGATE`: next call opens a class Check-In (NOT a
    // missing-power ask), and Owner `StopAsking` permits subsequent direct calls without Check-In.
    let class_ask_call_id = CallId(id("class-ask-after-always"));
    let CallAnswer::Held {
        receipt: class_ask_receipt,
        ..
    } = vault.call_with_id(
        Some(resident.key),
        class_ask_call_id,
        verbs::GLOBAL,
        frame_of(&GlobalArgs {
            category: "idea".into(),
            title: "ClassAskAfterAlways".into(),
            body: "Permitted via StopAsking".into(),
            tags: vec![],
            client_version: None,
        }),
        home(),
    )
    else {
        panic!("expected OUTBOUND_SEND class Check-In before StopAsking");
    };
    assert_eq!(class_ask_receipt.end, ReceiptEnd::Held);
    let class_asks = vault.open_asks();
    assert_eq!(class_asks.len(), 1);
    assert!(
        class_asks[0].opening.is_none(),
        "standing feedback.power.global must not re-open a missing-power ask"
    );
    done(
        vault.answer_ask_with(&class_asks[0], Reply::StopAsking),
        &Name::new("checkin.answer"),
    );
    let stop_receipts = vault.ticks(12);
    let ended_stop = final_receipt_for(&stop_receipts, class_ask_call_id)
        .expect("StopAsking call should drain via HttpPort");
    assert_eq!(
        (ended_stop.end, ended_stop.word.clone()),
        (ReceiptEnd::OutcomeRecorded, None)
    );
    assert_eq!(service.seen().len(), 3);

    // Subsequent `feedback.global` call by same resident executes and journals IMMEDIATELY without Check-In.
    let direct_call_id = CallId(id("direct-after-always"));
    let (direct_raw, direct_receipt) = done(
        vault.call_with_id(
            Some(resident.key),
            direct_call_id,
            verbs::GLOBAL,
            frame_of(&GlobalArgs {
                category: "idea".into(),
                title: "DirectAfterAlways".into(),
                body: "No ask needed".into(),
                tags: vec![],
                client_version: None,
            }),
            home(),
        ),
        &verbs::GLOBAL,
    );
    assert!(
        vault.open_asks().is_empty(),
        "direct call after ApproveAlways + StopAsking must not open a Check-In ask"
    );
    assert_eq!(
        (direct_receipt.end, direct_receipt.word.clone()),
        (ReceiptEnd::IntentWritten, None)
    );
    assert_bytes_contain_none(
        &direct_raw,
        &["DirectAfterAlways", "No ask needed"],
        "feedback.global direct write answer",
    );
    let direct_sent: GlobalSent = decode(&direct_raw);
    assert_eq!(
        direct_sent,
        GlobalSent {
            item: direct_call_id.0,
            queued: true,
            request_number: 0,
        }
    );
    let direct_receipts = vault.ticks(8);
    let ended_direct = final_receipt_for(&direct_receipts, direct_call_id)
        .expect("direct call after ApproveAlways should drain via HttpPort");
    assert_eq!(
        (ended_direct.end, ended_direct.word.clone()),
        (ReceiptEnd::OutcomeRecorded, None)
    );
    assert_eq!(service.seen().len(), 4);

    // 6. Explicit `grant.give` of `feedback.power.global` + `Mode::NeverAsk` for `classes::OUTBOUND_SEND`
    //    enables direct `feedback.global` without Check-In.
    let resident2 = let_in_delegate(&mut vault, "resident-granted");
    vault.give(
        Holder::person(resident2.person),
        None,
        &[power_global()],
        Reach::Vault,
    );
    vault.never_ask_for(classes::OUTBOUND_SEND);

    let granted_call_id = CallId(id("direct-after-grant"));
    let (granted_raw, granted_receipt) = done(
        vault.call_with_id(
            Some(resident2.key),
            granted_call_id,
            verbs::GLOBAL,
            frame_of(&GlobalArgs {
                category: "idea".into(),
                title: "DirectAfterGrant".into(),
                body: "Explicit grant works".into(),
                tags: vec![],
                client_version: None,
            }),
            home(),
        ),
        &verbs::GLOBAL,
    );
    assert!(vault.open_asks().is_empty());
    assert_eq!(
        (granted_receipt.end, granted_receipt.word.clone()),
        (ReceiptEnd::IntentWritten, None)
    );
    let granted_sent: GlobalSent = decode(&granted_raw);
    assert_eq!(
        granted_sent,
        GlobalSent {
            item: granted_call_id.0,
            queued: true,
            request_number: 0,
        }
    );
    let granted_receipts = vault.ticks(8);
    let ended_granted = final_receipt_for(&granted_receipts, granted_call_id)
        .expect("explicitly granted resident call should drain via HttpPort");
    assert_eq!(
        (ended_granted.end, ended_granted.word.clone()),
        (ReceiptEnd::OutcomeRecorded, None)
    );
    assert_eq!(service.seen().len(), 5);

    // Retained write-answer tables never hold user-authored words (closes the vault to scan).
    for secret in [
        "SecretGlobalTitleOnce",
        "SecretGlobalBodyOnce",
        "SecretGlobalTagOnce",
        "DirectAfterAlways",
        "DirectAfterGrant",
    ] {
        let tables = vault.tables_holding(secret.as_bytes());
        assert!(
            !tables.iter().any(|t| t.starts_with("gate.kept")),
            "retained write answer table leaked {secret:?}: {tables:?}"
        );
    }
}

#[test]
fn global_host_kill_switch_and_non_owner_setting_guard() {
    let default_service = mock_feedback_server();
    let custom_service = mock_feedback_server();
    let mut vault = open_vault(&[
        ("oneiron.dev", &default_service),
        ("custom.feedback.example", &custom_service),
    ]);
    vault.never_ask_for(classes::OUTBOUND_SEND);

    let resident = let_in_delegate(&mut vault, "resident-settings");
    vault.give(
        Holder::person(resident.person),
        None,
        &[power_global()],
        Reach::Vault,
    );

    // 1. Non-Owner setting writes to `feedback.global_host` and `feedback.global_enabled` are refused or held.
    for (key, value) in [
        (keys::GLOBAL_HOST, SettingValue::Text("evil.example".into())),
        (keys::GLOBAL_ENABLED, SettingValue::Bool(false)),
    ] {
        let answer = vault.set(Some(resident.key), key.clone(), value);
        assert!(
            matches!(answer, CallAnswer::Refused { .. } | CallAnswer::Held { .. }),
            "non-Owner setting write to {key} must not apply directly: {answer:?}"
        );
    }

    // 2. Owner sets `feedback.global_host = "custom.feedback.example"` -> routes to custom host.
    let set_host = vault.set(
        None,
        keys::GLOBAL_HOST,
        SettingValue::Text("custom.feedback.example".into()),
    );
    vault.done_or_confirmed(set_host, &SET);

    let custom_call_id = CallId(id("custom-host-call"));
    let (custom_raw, custom_receipt) = done(
        vault.call_with_id(
            Some(resident.key),
            custom_call_id,
            verbs::GLOBAL,
            frame_of(&GlobalArgs {
                category: "bug".into(),
                title: "CustomHostRouting".into(),
                body: "Routes to custom host".into(),
                tags: vec![],
                client_version: None,
            }),
            home(),
        ),
        &verbs::GLOBAL,
    );
    assert_eq!(
        (custom_receipt.end, custom_receipt.word.clone()),
        (ReceiptEnd::IntentWritten, None)
    );
    let custom_sent: GlobalSent = decode(&custom_raw);
    assert_eq!(
        custom_sent,
        GlobalSent {
            item: custom_call_id.0,
            queued: true,
            request_number: 0,
        }
    );
    let receipts = vault.ticks(8);
    let ended = final_receipt_for(&receipts, custom_call_id).expect("custom host call drains");
    assert_eq!(
        (ended.end, ended.word.clone()),
        (ReceiptEnd::OutcomeRecorded, None)
    );
    assert_eq!(custom_service.seen().len(), 1);
    assert_eq!(default_service.seen().len(), 0);

    // 3. Malformed host refuses `feedback.invalid_host` BEFORE any network call (0 sends).
    let set_bad_host = vault.set(
        None,
        keys::GLOBAL_HOST,
        SettingValue::Text("https://custom.feedback.example/extra".into()),
    );
    vault.done_or_confirmed(set_bad_host, &SET);

    let bad_host_err = refused(vault.owner_answer(
        verbs::GLOBAL,
        &GlobalArgs {
            category: "bug".into(),
            title: "BadHostTest".into(),
            body: "Must refuse before send".into(),
            tags: vec![],
            client_version: None,
        },
        home(),
    ));
    assert_eq!(bad_host_err.word, words::INVALID_HOST);
    vault.ticks(4);
    assert_eq!(custom_service.seen().len(), 1);
    assert_eq!(default_service.seen().len(), 0);

    // 4. Kill switch `feedback.global_enabled = false` refuses `feedback.global_disabled` BEFORE any send,
    // even for Owner and standing `feedback.power.global` holders.
    let reset_host = vault.set(None, keys::GLOBAL_HOST, SettingValue::Text(String::new()));
    vault.done_or_confirmed(reset_host, &SET);
    let disable = vault.set(None, keys::GLOBAL_ENABLED, SettingValue::Bool(false));
    vault.done_or_confirmed(disable, &SET);

    let disabled_owner = refused(vault.owner_answer(
        verbs::GLOBAL,
        &GlobalArgs {
            category: "bug".into(),
            title: "DisabledOwner".into(),
            body: "Must refuse".into(),
            tags: vec![],
            client_version: None,
        },
        home(),
    ));
    assert_eq!(disabled_owner.word, words::GLOBAL_DISABLED);

    let disabled_holder = refused(vault.call_as(
        &resident.key,
        verbs::GLOBAL,
        &GlobalArgs {
            category: "bug".into(),
            title: "DisabledHolder".into(),
            body: "Must refuse".into(),
            tags: vec![],
            client_version: None,
        },
        home(),
    ));
    assert_eq!(disabled_holder.word, words::GLOBAL_DISABLED);

    vault.ticks(4);
    assert_eq!(custom_service.seen().len(), 1);
    assert_eq!(default_service.seen().len(), 0);

    // Refused calls wrote no extra `feedback.global_sent` audit rows.
    let sent_rows: ListPage = vault.done_by(
        Some(resident.key),
        verbs::LIST,
        &ListArgs {
            scope: Some(FeedbackScope::Global),
            category: None,
            limit: None,
            after: None,
        },
        home(),
    );
    assert_eq!(sent_rows.items.len(), 1);
    assert_eq!(sent_rows.items[0].item, custom_call_id.0);
}
