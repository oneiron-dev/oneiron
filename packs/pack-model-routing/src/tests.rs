//! The declaration and the spine's own pure parts, on their own. The ported rules (`cooldown`, `call_deadline`,
//! `quote` and the rest) carry their properties at the foot of their own files.

use crate::forms::{AfterFailure, CallKind, Failure, FailureClass, Finish, ImageContent, InputUsage, LoginHandle, Message, ModelLimits, OutputUsage, Part, ReasoningKind, Role, Route, SlotAnswer, SlotRequest, SpentKind, StreamEvent, Terminal, ToolSpec, Usage};
use crate::{PACK, declaration, keys, port, schema_fit, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{Access, PortCall, Undo};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn the_declaration_is_valid_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

#[test]
fn every_name_the_declaration_uses_is_under_the_packs_own_and_every_key_is_normal() {
    let d = declaration();
    let names = d.verbs.iter().map(|verb| &verb.name).chain(d.kinds.iter().map(|kind| &kind.name)).chain(d.keys.iter().map(|key| &key.name)).chain(&d.words.error_words).chain(&d.words.receipt_words);
    for name in names {
        assert!(name.is_under(&PACK), "{name} is not under {PACK}");
    }
    assert!(d.keys.iter().all(|key| key.set_by.is_normal()), "the pack has no risky key");
    assert!(d.requests.shapes.is_empty(), "the pack makes no request outside the vault");
}

#[test]
fn every_verb_the_declaration_names_has_an_entry_in_the_body_and_no_entry_is_undeclared() {
    let declared: BTreeSet<_> = declaration().verbs.into_iter().map(|verb| verb.name).collect();
    use verbs::*;
    let entries: BTreeSet<_> = CALLS.iter().map(|(name, _)| name.clone()).chain(ATTEMPTS).chain([OFFERS, BIND, CHOOSE, COOLDOWN_CLEAR, PROBE_OUT, HERE_REPORT, RETIRE_NOTIFY, PROVIDER_PUT, PROVIDER_REMOVE, MODEL_PUT, MODEL_REMOVE, OFFER_PUT, OFFER_REMOVE, SEASON_PUT, SEASON_REMOVE]).collect();
    assert_eq!(declared, entries);
}

#[test]
fn only_the_attempt_verbs_reach_a_filler_and_only_the_paid_ones_hold_money_and_only_the_unkept_twins_keep_no_answer() {
    let d = declaration();
    let serve = PortCall::new(port::SLOT, port::SERVE);
    for verb in &d.verbs {
        let attempt = verbs::ATTEMPTS.contains(&verb.name);
        assert_eq!(verb.ports.contains(&serve), attempt, "{} and the port's serve", verb.name);
        let paid = verb.name == verbs::ATTEMPT_PAID || verb.name == verbs::ATTEMPT_PAID_UNKEPT;
        assert_eq!(verb.money.is_some(), paid, "{} and money", verb.name);
        let unkept = [verbs::GENERATE_UNKEPT, verbs::ATTEMPT_FREE_UNKEPT, verbs::ATTEMPT_PAID_UNKEPT].contains(&verb.name);
        assert_eq!(verb.answer_not_kept, unkept, "{} and its kept answer", verb.name);
    }
    // A pack's own job goes with no ask only when its verb is not one-way.
    for job in &d.jobs {
        let verb = d.verbs.iter().find(|verb| verb.name == job.name).expect("a job is also a verb");
        assert!(!matches!(verb.access, Access::Write { undo: Undo::OneWay, .. }), "the job {} would ask a person at every firing", job.name);
        assert!(d.grant_asked.powers.contains(&job.name));
    }
}

#[test]
fn the_default_of_each_key_is_the_number_the_old_code_held() {
    let d = declaration();
    let int = |key: &core_pack_api::base::register::Name| d.keys.iter().find(|decl| &decl.name == key).and_then(|decl| decl.default.as_int());
    // Read in the old files: `models/cooldown.rs` (HEALTH_REST_SECS 5, HEALTH_REST_MAX_SECS 60, STABLE_SUCCESSES 3,
    // STABLE_SECS 30, PROBE_HOLD_MAX_SECS 1800, and the backoff that doubles per strike), `models/outbound_wait.rs`
    // (LONG_OUTBOUND_WAIT 30 s), `models/media.rs` (PROVIDER_UNAVAILABLE_RETRY_SECS 5). The first and the longest
    // rest (600 s, 8 days) are the pack design's table: the old engine shipped them in a file of policy defaults.
    let expected = [
        (keys::HEALTH_REST_FIRST_SECS, 5),
        (keys::HEALTH_REST_LONGEST_SECS, 60),
        (keys::HEALTH_STABLE_ANSWERS, 3),
        (keys::HEALTH_STABLE_SECS, 30),
        (keys::HEALTH_PROBE_HOLD_LONGEST_SECS, 1800),
        (keys::COOLDOWN_FIRST_SECS, 600),
        (keys::COOLDOWN_GROWTH, 2),
        (keys::COOLDOWN_LONGEST_SECS, 691_200),
        (keys::UNAVAILABLE_RETRY_AFTER_SECS, 5),
        (keys::SCHEMA_ATTEMPTS, 3),
    ];
    for (key, value) in expected {
        assert_eq!(int(&key), Some(value), "{key}");
    }
    let days = d.keys.iter().find(|decl| decl.name == keys::RETIRE_NOTICE_DAYS).map(|decl| decl.default.clone());
    assert_eq!(days, Some(Value::List(vec![Value::Int(60), Value::Int(30), Value::Int(7)])));
}

/// The rule of the old `models/walk.rs`, `ends_call`: only a failure of the request itself ends a call.
#[test]
fn only_a_failure_of_the_request_itself_ends_a_call_and_a_cut_after_the_send_is_not_known_and_every_other_class_hands_on() {
    use FailureClass::*;
    let ends: BTreeSet<_> = FailureClass::ALL.iter().copied().filter(|class| class.after() == AfterFailure::EndCall).collect();
    assert_eq!(ends, BTreeSet::from([InvalidRequest, ContextExceeded, ContentFiltered, Unsupported]));
    let not_known: Vec<_> = FailureClass::ALL.iter().copied().filter(|class| class.after() == AfterFailure::NotKnown).collect();
    assert_eq!(not_known, vec![CutAfterSend]);
    let hands_on = FailureClass::ALL.iter().filter(|class| class.after() == AfterFailure::HandOn).count();
    assert_eq!(hands_on, 9, "rate_limited, quota_spent, server_error, timeout, not_sent, route_refused, auth, seat_signed_out, empty");
    let words: BTreeSet<_> = FailureClass::ALL.iter().map(|class| class.word()).collect();
    assert_eq!(words.len(), FailureClass::ALL.len(), "one word for each class");
    assert!(declaration().words.error_words.iter().filter(|word| word.as_str().starts_with("model.failure.")).count() == 14);
}

/// The rule of the old `provider_finish_reason`.
#[test]
fn a_providers_finish_reason_never_reads_as_one_the_engine_wrote() {
    assert_eq!(Finish::of_provider("pause_turn"), Finish::Other { name: "pause_turn".to_string() });
    assert_eq!(Finish::of_provider("fallback:x"), Finish::Other { name: "provider:fallback:x".to_string() });
    assert_eq!(Finish::of_provider("authored:y"), Finish::Other { name: "provider:authored:y".to_string() });
}

fn part() -> impl Strategy<Value = Part> {
    let text = "[a-z ]{0,12}";
    prop_oneof![
        (text, proptest::option::of(text)).prop_map(|(text, signature)| Part::Text { text, signature }),
        (text, text).prop_map(|(text, data)| Part::Reasoning { text, signature: None, kind: ReasoningKind::Encrypted, data: Some(data) }),
        (text, text).prop_map(|(call_id, name)| Part::ToolCall { call_id, name, input: "{\"a\": 1}".to_string(), signature: None }),
        (text, any::<bool>()).prop_map(|(call_id, is_error)| Part::ToolResult { call_id, output: "null".to_string(), is_error }),
        text.prop_map(|url| Part::Image { media_type: "image/png".to_string(), image: ImageContent::Url { url } }),
        text.prop_map(|data| Part::Audio { media_type: "audio/wav".to_string(), data }),
        proptest::collection::vec(-1.0f32..1.0, 0..4).prop_map(|values| Part::Vector { values }),
        (any::<u32>(), -1.0f32..1.0).prop_map(|(index, score)| Part::Score { index, score }),
    ]
}

fn terminal() -> Terminal {
    let usage = Usage { input: InputUsage { total: 9, cache_read: 3, cache_write: 1 }, output: OutputUsage { total: 4, text: 3, reasoning: 1 } };
    Terminal { finish: Finish::Other { name: "pause".to_string() }, usage: Some(usage), model_answered: Some("a-model".to_string()) }
}

proptest! {
    /// The forms of the port travel as postcard: what a filler is handed is what the walk sent, and back.
    #[test]
    fn a_request_and_an_answer_of_the_port_read_back_as_they_were_written(parts in proptest::collection::vec(part(), 0..6), secs in any::<u64>(), deadline in proptest::option::of(any::<u64>())) {
        let id = Id::of(Purpose::new("model.tests"), &[b"a login"]);
        let route = Route { provider: "a-provider".to_string(), codec: "openai.chat".to_string(), host: Some("models.example.com".to_string()), base_path: "/v1".to_string(), login: Some(LoginHandle { login: id, account: id }) };
        let request = SlotRequest {
            kind: CallKind::Generate,
            model: "a-model".to_string(),
            route,
            messages: vec![Message { role: Role::User, parts: parts.clone() }],
            tools: vec![ToolSpec { name: "look".to_string(), description: "looks".to_string(), input_schema: "{}".to_string() }],
            params: BTreeMap::from([("temperature".to_string(), "0.5".to_string())]),
            provider_options: BTreeMap::new(),
            schema: Some("{\"type\": \"object\"}".to_string()),
            deadline: deadline.map(Moment),
            limits: ModelLimits { tool_calling: true, context_tokens: secs, ..ModelLimits::default() },
            voice: Some("a-voice".to_string()),
        };
        let read: SlotRequest = postcard::from_bytes(&postcard::to_allocvec(&request).expect("plain data")).expect("it reads back");
        prop_assert_eq!(read, request);
        let failure = Failure { retry_after_secs: Some(secs), resets_at: vec![secs], spent: Some(SpentKind::Window), ..Failure::of(FailureClass::QuotaSpent) };
        let events = [StreamEvent::TextDelta { part_id: "p1".to_string(), text: "a".to_string() }, StreamEvent::Done { message: Message { role: Role::Assistant, parts: parts.clone() }, terminal: terminal() }, StreamEvent::Failed(failure.clone())];
        for answer in [SlotAnswer::Served { parts: parts.clone(), terminal: terminal() }, SlotAnswer::Failed(failure.clone())] {
            let read: SlotAnswer = postcard::from_bytes(&postcard::to_allocvec(&answer).expect("plain data")).expect("it reads back");
            prop_assert_eq!(read, answer);
        }
        for event in events {
            let read: StreamEvent = postcard::from_bytes(&postcard::to_allocvec(&event).expect("plain data")).expect("it reads back");
            prop_assert_eq!(read, event);
        }
    }

    /// The rule of the old `LlmRequest::wire_params`: the marker never reaches a wire, a third party is sent none of
    /// the parameters it names, an own server and this device are sent them all, and a marker that is no array of
    /// names makes the request itself wrong.
    #[test]
    fn a_parameter_named_own_server_only_reaches_no_third_party_and_the_marker_reaches_no_wire(names in proptest::collection::btree_set("[a-e]", 0..5), marked in proptest::collection::btree_set("[a-e]", 0..5)) {
        use crate::forms::{Locality, OWN_SERVER_ONLY_PARAM, wire_params};
        let mut params: BTreeMap<String, String> = names.iter().map(|name| (name.clone(), "1".to_string())).collect();
        let list: Vec<String> = marked.iter().map(|name| format!("\"{name}\"")).collect();
        params.insert(OWN_SERVER_ONLY_PARAM.to_string(), format!("[{}]", list.join(", ")));
        let hosted = wire_params(&params, Locality::ThirdParty).expect("the marker is an array of names");
        prop_assert_eq!(hosted.keys().cloned().collect::<BTreeSet<_>>(), names.difference(&marked).cloned().collect::<BTreeSet<_>>());
        for locality in [Locality::OwnServer, Locality::OnDevice] {
            let own = wire_params(&params, locality).expect("the marker is an array of names");
            prop_assert_eq!(own.keys().cloned().collect::<BTreeSet<_>>(), names.clone());
        }
        for wrong in ["\"a\"", "[1]", "{}", "not json"] {
            params.insert(OWN_SERVER_ONLY_PARAM.to_string(), wrong.to_string());
            prop_assert!(wire_params(&params, Locality::OwnServer).is_none(), "{} is no array of names", wrong);
        }
    }

    /// A reply that is no JSON never fits; an object fits a schema of an object exactly when it has every key the
    /// schema requires.
    #[test]
    fn a_reply_fits_its_schema_only_when_it_parses_and_holds_every_required_key(words in "[a-z ]{0,20}", has in proptest::collection::btree_set("[a-c]", 0..3), required in proptest::collection::btree_set("[a-c]", 0..3)) {
        let text = |text: String| vec![Part::Text { text, signature: None }];
        let keys: Vec<String> = required.iter().map(|key| format!("\"{key}\"")).collect();
        let schema = format!("{{\"type\": \"object\", \"required\": [{}]}}", keys.join(", "));
        prop_assert!(!schema_fit::fits(&schema, &text(format!("so: {words}"))), "words are no JSON");
        let fields: Vec<String> = has.iter().map(|key| format!("\"{key}\": 1")).collect();
        let reply = format!("{{{}}}", fields.join(", "));
        prop_assert_eq!(schema_fit::fits(&schema, &text(reply.clone())), required.is_subset(&has));
        prop_assert!(!schema_fit::fits("{\"type\": \"array\"}", &text(reply)), "an object is no array");
    }
}
