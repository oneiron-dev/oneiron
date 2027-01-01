use crate::forms::{
    AfterFailure, CallKind, FailureClass, Finish, ModelLimits, OfferRow, PaidBy, Part, after, of_refused_fill,
};
use crate::{declaration, port, schema_fit, verbs};
use core_pack_api::{Access, PortCall, Undo};
use proofs_host::models::encode;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn model(id: &str) -> crate::forms::Model {
    crate::forms::Model {
        id: id.into(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 100,
        max_output_tokens: 10,
        prices: Default::default(),
        descriptions: ["short".into(), "longer".into(), String::new(), String::new()],
        scores: vec![],
        retires_at: None,
        abilities: vec![],
    }
}

#[test]
fn only_attempts_may_send_and_only_paid_attempts_may_charge() {
    let d = declaration();
    let serve = PortCall::new(port::SLOT, port::SERVE);
    let paid = [verbs::ATTEMPT_PAID, verbs::ATTEMPT_PAID_UNKEPT];
    let unkept = [verbs::ATTEMPT_FREE_UNKEPT, verbs::ATTEMPT_PAID_UNKEPT];
    for verb in &d.verbs {
        let name = &verb.name;
        let attempt = verbs::ATTEMPTS.contains(name);
        assert_eq!(verb.effects.contains(&crate::effects::REQUEST_SENT), attempt, "{name}");
        assert_eq!(verb.ports.contains(&serve), attempt, "{name}");
        assert_eq!(verb.money.is_some(), paid.contains(name), "{name}");
        assert_eq!(verb.answer_not_kept, unkept.contains(name) || verbs::UNKEPT_CALLS.contains(name), "{name}");
        if name.as_str().ends_with(".put") || name.as_str().ends_with(".remove") {
            assert!(matches!(verb.access, Access::Write { undo: Undo::Unstated, .. }));
        }
        assert!(!name.as_str().contains("probe"));
    }
    let declared = |name| d.verbs.iter().any(|verb| verb.name == name);
    assert!(verbs::ATTEMPTS.into_iter().all(declared));
    let [job] = d.jobs.as_slice() else { panic!("only the availability report runs") };
    assert_eq!(job.name, verbs::HERE_REPORT);
    let job = d.verbs.iter().find(|verb| verb.name == job.name).unwrap();
    assert!(!matches!(job.access, Access::Write { undo: Undo::OneWay, .. }));
    assert!(d.grant_asked.powers.contains(&job.name));
    assert!(d.words.role_presets.iter().flat_map(|p| &p.powers).cloned().all(declared));
    assert!(d.words.error_words.contains(&crate::words::PAID_NOT_CARRIED));
}

#[test]
fn each_declared_failure_has_one_word_and_one_disposition() {
    use crate::words::failure::*;
    use AfterFailure::{EndCall, HandOn, NotKnown};
    let expected = [
        (RATE_LIMITED, HandOn),
        (QUOTA_SPENT, HandOn),
        (SERVER_ERROR, HandOn),
        (TIMEOUT, HandOn),
        (NOT_SENT, HandOn),
        (ROUTE_REFUSED, HandOn),
        (AUTH, HandOn),
        (SEAT_SIGNED_OUT, HandOn),
        (EMPTY, HandOn),
        (INVALID_REQUEST, EndCall),
        (CONTEXT_EXCEEDED, EndCall),
        (CONTENT_FILTERED, EndCall),
        (UNSUPPORTED, EndCall),
        (CUT_AFTER_SEND, NotKnown),
    ];
    assert_eq!(FailureClass::ALL.map(|c| (c.word(), after(c))), expected);
    let words: BTreeSet<_> = expected.into_iter().map(|(word, _)| word).collect();
    assert_eq!(words.len(), FailureClass::ALL.len());
    let declared: BTreeSet<_> = declaration()
        .words
        .error_words
        .into_iter()
        .filter(|word| word.as_str().starts_with("model.failure."))
        .collect();
    assert_eq!(words, declared);
}

#[test]
fn a_providers_finish_reason_never_reads_as_one_the_engine_wrote() {
    assert_eq!(Finish::of_provider("pause_turn"), Finish::Other { name: "pause_turn".to_string() });
    assert_eq!(Finish::of_provider("fallback:x"), Finish::Other { name: "provider:fallback:x".to_string() });
    assert_eq!(Finish::of_provider("authored:y"), Finish::Other { name: "provider:authored:y".to_string() });
}

proptest! {


    #[test]
    fn a_parameter_named_own_server_only_reaches_no_third_party_and_the_marker_reaches_no_wire(names in proptest::collection::btree_set("[a-e]", 0..5), marked in proptest::collection::btree_set("[a-e]", 0..5)) {
        use crate::forms::{Locality, OWN_SERVER_ONLY_PARAM, wire_params};
        let mut params: BTreeMap<String, String> = names.iter().map(|name| (name.clone(), "1".to_string())).collect();
        params.insert(OWN_SERVER_ONLY_PARAM.to_string(), serde_json::to_string(&marked).unwrap());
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


    #[test]
    fn a_reply_fits_its_schema_only_when_it_parses_and_holds_every_required_key(words in "[a-z ]{0,20}", has in proptest::collection::btree_set("[a-c]", 0..3), required in proptest::collection::btree_set("[a-c]", 0..3)) {
        let text = |text: String| vec![Part::Text { text, signature: None }];
        let schema = serde_json::json!({"type": "object", "required": required}).to_string();
        prop_assert!(!schema_fit::fits(&schema, &text(format!("so: {words}"))), "plain text");
        let fields: BTreeMap<_, _> = has.iter().map(|name| (name, 1)).collect();
        let reply = serde_json::to_string(&fields).unwrap();
        prop_assert_eq!(schema_fit::fits(&schema, &text(reply.clone())), required.is_subset(&has));
        prop_assert!(!schema_fit::fits("{\"type\": \"array\"}", &text(reply)), "an object is no array");
    }
}

#[test]
fn only_a_refusal_of_the_gate_from_before_the_fillers_entry_hands_on_and_every_other_refusal_of_a_fill_is_an_end_not_known() {
    use crate::forms::{FILL_REFUSED_BEFORE_ITS_ENTRY, FILL_ROUTE_REFUSED_BEFORE_ITS_ENTRY};
    for word in FILL_REFUSED_BEFORE_ITS_ENTRY.iter().chain(&FILL_ROUTE_REFUSED_BEFORE_ITS_ENTRY) {
        assert_eq!(after(of_refused_fill(word)), AfterFailure::HandOn, "{word}");
    }
    assert_eq!(of_refused_fill("scope.not_a_member"), FailureClass::RouteRefused);
    for word in ["secret.answer_withheld", "gate.read_outcome_unknown", "gate.fill_changed", "gate.send_outcome_unknown", "a-filler.unreadable", "scope.outside_the_world", "gate.a_word_this_build_does_not_know"] {
        assert_eq!(after(of_refused_fill(word)), AfterFailure::NotKnown, "{word}");
    }
}

#[test]
fn an_integer_schema_accepts_integral_numbers_but_not_fractions_or_strings() {
    let schema = r#"{"type":"integer"}"#;
    for (text, expected) in [("1.0", true), ("1.5", false), (r#""1""#, false)] {
        let reply = [Part::Text {
            text: text.into(),
            signature: None,
        }];
        assert_eq!(schema_fit::fits(schema, &reply), expected, "{text}");
    }
}

#[test]
fn a_reply_is_held_to_its_schema_at_every_depth_and_a_schema_with_a_keyword_that_is_not_checked_or_nested_too_deep_has_a_fault()
 {
    use crate::schema_fit::{DEPTH, fault, fits};
    let schema = r#"{"type": "object", "required": ["title", "item"], "additionalProperties": false, "properties": {"title": {"type": "string"}, "item": {"type": "object", "required": ["kind"], "properties": {"kind": {"enum": ["a", "b"]}, "sizes": {"type": "array", "items": {"type": "integer"}}}}}}"#;
    let reply = |text: &str| vec![Part::Text { text: text.to_string(), signature: None }];
    assert_eq!(fault(schema), None);
    assert!(fits(schema, &reply(r#"{"title": "a title", "item": {"kind": "a", "sizes": [1, 2]}}"#)));
    assert!(
        !fits(schema, &reply(r#"{"title": 5, "item": {"kind": "a"}}"#)),
        "a number where the schema names a string"
    );
    assert!(!fits(schema, &reply(r#"{"title": "t", "item": {"kind": "c"}}"#)), "a nested value outside its enum");
    assert!(!fits(schema, &reply(r#"{"title": "t", "item": {}}"#)), "a nested required key is missing");
    assert!(
        !fits(schema, &reply(r#"{"title": "t", "item": {"kind": "a", "sizes": [1, "two"]}}"#)),
        "an entry of the wrong type"
    );
    assert!(
        !fits(schema, &reply(r#"{"title": "t", "item": {"kind": "a"}, "more": 1}"#)),
        "a key the schema does not admit"
    );
    assert!(!fits("not json", &reply("{}")), "a schema that does not read fits no reply");
    for faulty in [
        "not json",
        "[1]",
        r#"{"type": "object", "minProperties": 1}"#,
        r#"{"properties": {"a": {"pattern": "x"}}}"#,
        r#"{"type": "text"}"#,
        r#"{"required": [1]}"#,
    ] {
        assert!(fault(faulty).is_some(), "{faulty}");
        assert!(!fits(faulty, &reply("{}")), "a schema with a fault fits no reply: {faulty}");
    }
    let nested = |depth: usize| format!("{}{{}}{}", r#"{"items": "#.repeat(depth), "}".repeat(depth));
    assert_eq!(
        (fault(&nested(DEPTH - 1)), fault(&nested(DEPTH)).is_some()),
        (None, true),
        "the ceiling of a schema's depth"
    );
}

#[test]
fn a_reply_that_does_not_fit_is_asked_again_only_over_a_route_attested_as_no_third_partys_and_at_most_the_settings_count() {
    use crate::forms::Locality;
    use crate::schema_fit::asks_again;
    assert!(asks_again(Some(Locality::OnDevice), 1, 3) && asks_again(Some(Locality::OwnServer), 2, 3));
    assert!(!asks_again(Some(Locality::OnDevice), 3, 3), "at most the count in all");
    assert!(!asks_again(Some(Locality::ThirdParty), 1, 3) && !asks_again(None, 1, 3), "a third party's, and a route nobody attests");
}

#[test]
fn a_raw_spelling_of_a_typed_control_needs_the_ability_the_typed_field_needs_and_a_request_names_the_spellings_its_model_admits() {
    use crate::forms::{ModelAbility, RAW_JSON_CONTROLS, RAW_TOOL_CONTROLS, raw_control_needs, raw_controls_admitted};
    assert!(RAW_TOOL_CONTROLS.iter().all(|name| raw_control_needs(name, "1") == Some(ModelAbility::ToolCalling)));
    assert!(RAW_JSON_CONTROLS.iter().all(|name| raw_control_needs(name, "1") == Some(ModelAbility::JsonResponse)));
    let json = Some(ModelAbility::JsonResponse);
    assert_eq!((raw_control_needs("response_format", r#"{"type": "text"}"#), raw_control_needs("response_format", r#"{"type": "json_schema"}"#)), (None, json));
    assert_eq!((raw_control_needs("output_config", "{}"), raw_control_needs("output_config", r#"{"format": {}}"#)), (None, json));
    assert_eq!((raw_control_needs("responseMimeType", r#""text/plain""#), raw_control_needs("response_mime_type", r#""application/json""#)), (None, json));
    assert_eq!(raw_control_needs("temperature", "0"), None);
    let limits = |tool_calling, json_response| ModelLimits { tool_calling, json_response, ..ModelLimits::default() };
    assert_eq!(raw_controls_admitted(&limits(false, false)), Vec::<String>::new());
    assert_eq!(raw_controls_admitted(&limits(true, false)).len(), RAW_TOOL_CONTROLS.len());
    assert_eq!(raw_controls_admitted(&limits(true, true)).len(), RAW_TOOL_CONTROLS.len() + RAW_JSON_CONTROLS.len());
}

pub(crate) fn offer(kind: CallKind, outside_agent: bool) -> OfferRow {
    OfferRow {
        name: "o".into(),
        model: "fam/m".into(),
        provider: "p".into(),
        wire_model: "m".into(),
        kinds: vec![kind],
        paid: PaidBy::Free,
        outside_agent,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    }
}

#[test]
fn unmarked_rows_keep_the_six_field_wire_and_store_layout() {
    use crate::forms::{Offer, RowsChanged};
    use core_pack_api::rows::{form, scope::Place, store::Want};
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, id};

    let plain = offer(CallKind::Generate, false);
    let marked = offer(CallKind::Generate, true);
    let old: Offer = plain.clone().offer();
    let before = encode(&("o", "fam/m", "p", "m", [CallKind::Generate].as_slice(), PaidBy::Free));
    assert_eq!(encode(&old), before);
    assert_eq!(encode(&plain), before);
    assert_eq!(encode(&marked), [before.as_slice(), &[1]].concat());
    assert_eq!(form::encode(&plain).unwrap(), form::encode(&old).unwrap());
    assert_ne!(form::encode(&marked).unwrap(), form::encode(&old).unwrap());

    let body = crate::body();
    let cx = call_of_a_person(Place::whole_world(id("offer")), 7, Default::default());
    let pack = BodyAlone::new(&body, cx, Rows::default(), []);
    let put = |args| pack.call(&verbs::OFFER_PUT, args);
    for (suffix, row) in [(&[][..], &plain), (&[0], &plain), (&[1], &marked)] {
        let answer = put([before.as_slice(), suffix].concat()).unwrap();
        assert_eq!(answer.output, encode(&RowsChanged { put: 1, removed: 0 }));
        let [Want::Put(draft)] = answer.batch.wants.as_slice() else { panic!("expected one offer") };
        assert_eq!(draft.body, form::encode(row).unwrap());
    }
    for bad in [
        [before.as_slice(), &[1, 0]].concat(),
        [before.as_slice(), &[0, 0]].concat(),
        [before.as_slice(), &[7]].concat(),
        before[..before.len() - 1].to_vec(),
    ] {
        assert_eq!(put(bad).unwrap_err().word, crate::words::UNREADABLE);
    }
    assert_eq!(marked.offer(), old);
}

fn a_prefix(of_a_model: &'static str) -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just(of_a_model.to_string()),
        "\\PC{1,12}"
    ]
}

/// The body fields an Owner may state on an offer for one role: none, or a few, each value JSON text.
fn some_body_fields() -> impl Strategy<Value = BTreeMap<String, String>> {
    let value = prop_oneof![
        Just("\"query\"".to_string()),
        Just("{\"k\":[1,null]}".to_string()),
        "[1-9]{1,3}"
    ];
    proptest::collection::btree_map("\\PC{1,12}", value, 0..3)
}

proptest! {
    #[test]
    fn an_offers_row_with_a_body_field_is_all_eleven_fields_and_one_with_none_keeps_the_bytes_it_had(
        mark: bool,
        prefixes in (a_prefix("query: "), a_prefix("passage: ")),
        fields in (some_body_fields(), some_body_fields()),
        after: u8,
    ) {
        use core_pack_api::rows::form;
        use serde_json::json;
        let base = ("o", "fam/m", "p", "m", vec![CallKind::Embed], PaidBy::Free);
        let prefixed = !(prefixes.0.is_empty() && prefixes.1.is_empty());
        for fields in [Default::default(), fields] {
            let fielded = !(fields.0.is_empty() && fields.1.is_empty());
            let row = OfferRow {
                question_prefix: prefixes.0.clone(),
                document_prefix: prefixes.1.clone(),
                question_fields: fields.0.clone(),
                document_fields: fields.1.clone(),
                ..offer(CallKind::Embed, mark)
            };
            let (expected, previous) = if fielded {
                (encode(&(&base, mark, &prefixes, &fields)), Some(encode(&(&base, mark, &prefixes))))
            } else if prefixed {
                (encode(&(&base, mark, &prefixes)), Some(encode(&(&base, mark))))
            } else if mark {
                (encode(&(&base, true)), None)
            } else {
                (encode(&base), None)
            };
            let bytes = encode(&row);
            prop_assert_eq!(&bytes, &expected);
            let read = |data: &[u8]| postcard::from_bytes::<OfferRow>(data);
            prop_assert_eq!(&read(&bytes).unwrap(), &row);
            if let Some(previous) = previous {
                prop_assert!(read(&[bytes.as_slice(), &[after]].concat()).is_err());
                for end in previous.len() + 1..bytes.len() {
                    prop_assert!(read(&bytes[..end]).is_err(), "cut to {} of {}", end, bytes.len());
                }
            }
            let stored = form::encode(&row).unwrap();
            prop_assert_eq!(form::decode::<OfferRow>(&stored).unwrap(), row.clone());
            let mut names = json!({
                "name": "o", "model": "fam/m", "provider": "p", "wire_model": "m",
                "kinds": ["Embed"], "paid": "Free",
            });
            if mark || prefixed || fielded {
                names["outside_agent"] = json!(mark);
            }
            if prefixed || fielded {
                names["question_prefix"] = json!(prefixes.0);
                names["document_prefix"] = json!(prefixes.1);
            }
            if fielded {
                names["question_fields"] = json!(fields.0);
                names["document_fields"] = json!(fields.1);
            }
            prop_assert_eq!(stored, form::encode(&names).unwrap());
            let json = serde_json::to_value(&row).unwrap();
            for (name, present) in [
                ("outside_agent", mark),
                ("question_prefix", !prefixes.0.is_empty()),
                ("document_prefix", !prefixes.1.is_empty()),
                ("question_fields", !fields.0.is_empty()),
                ("document_fields", !fields.1.is_empty()),
            ] {
                prop_assert_eq!(json.get(name).is_some(), present, "{}", name);
            }
            prop_assert_eq!(serde_json::from_value::<OfferRow>(json).unwrap(), row);
        }
    }
}

proptest! {
    #[test]
    fn literal_loopback_endpoint_law(
        port in 1u16..=u16::MAX,
        ipv4 in any::<[u8; 4]>(),
        ipv6 in any::<[u16; 8]>(),
        label in "[a-z][a-z0-9-]{0,12}",
    ) {
        use crate::forms::is_literal_loopback_endpoint;

        let canonical = [format!("127.0.0.1:{port}"), format!("[::1]:{port}")];
        let v4 = core::net::Ipv4Addr::from(ipv4);
        let v6 = core::net::Ipv6Addr::from(ipv6);
        for endpoint in [
            canonical[0].clone(), canonical[1].clone(),
            format!("127.0.0.1:0{port}"), format!("[::1]:0{port}"),
            format!("{label}:{port}"), format!("{label}.local:{port}"),
            format!("{v4}:{port}"), format!("[{v6}]:{port}"),
        ] {
            prop_assert_eq!(is_literal_loopback_endpoint(&endpoint), canonical.contains(&endpoint));
        }
    }


    #[test]
    fn mixed_offer_list_and_high_sensitivity_bands_fail_closed(
        localities in proptest::collection::vec(
            prop_oneof![
                Just(crate::forms::Locality::OnDevice),
                Just(crate::forms::Locality::OwnServer),
                Just(crate::forms::Locality::ThirdParty),
            ],
            0..8,
        ),
        band in any::<u8>(),
        home in any::<bool>(),
    ) {
        use core_pack_api::rows::scope::level;
        use crate::forms::{Locality, OfferAble, OffersShown, PaidBy};
        use forms_model_call::{may_hand_to_model, served_on_this_machine_only};

        let able: Vec<OfferAble> = localities
            .iter()
            .enumerate()
            .map(|(idx, &locality)| OfferAble {
                offer: format!("offer-{idx}"),
                model: "family/m".into(),
                provider: format!("p-{idx}"),
                locality,
                paid: PaidBy::Free,
            })
            .collect();
        let shown = OffersShown {
            role: "extraction".into(),
            able,
            unable: Vec::new(),
        };
        let expected_home = !localities.is_empty()
            && localities.iter().all(|&loc| loc == Locality::OnDevice);
        prop_assert_eq!(served_on_this_machine_only(&shown), expected_home);

        let allowed = band == level::PUBLIC || (home && band <= level::UNSTAMPED);
        prop_assert_eq!(may_hand_to_model(band, home), allowed);
    }
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.10.0 77fcb3d4b5c7efc2c6a42850ad47f8d8c5e4d9294d3bbae35088041a9e9a18f1");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
