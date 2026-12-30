//! The declaration and the spine's own pure parts, on their own. The ported rules (`cooldown`, `call_deadline`,
//! `quote` and the rest) carry their properties at the foot of their own files.

use crate::forms::{
    AfterFailure, FailureClass, Finish, ImageContent, InputUsage, ModelLimits, OutputUsage, Part,
    ReasoningKind, Terminal, Usage, after, of_refused_fill,
};
use crate::{declaration, port, schema_fit, verbs};
use core_pack_api::{Access, PortCall, Undo};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

// The declaration says what is true (the guide's part 3): a request is sent by the attempt verbs alone, the leaf that
// hands it to a filler; the one job is the report; and no job or key stands that no code reads.
#[test]
fn only_the_attempt_verbs_declare_a_sent_request_and_the_one_job_is_the_report_and_no_key_stands_that_nothing_reads() {
    let d = declaration();
    let senders: BTreeSet<_> = d.verbs.iter().filter(|verb| verb.effects.contains(&crate::effects::REQUEST_SENT)).map(|verb| verb.name.clone()).collect();
    assert_eq!(senders, verbs::ATTEMPTS.into_iter().collect());
    assert_eq!(d.jobs.iter().map(|job| job.name.clone()).collect::<Vec<_>>(), vec![verbs::HERE_REPORT]);
    let unread = ["model.when_unpaid", "model.retire.every", "model.retire.notice_days"];
    assert!(d.keys.iter().all(|key| !unread.contains(&key.name.as_str())) && d.verbs.iter().all(|verb| verb.name.as_str() != "model.retire.notify"));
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
        let unkept = verbs::UNKEPT_CALLS.contains(&verb.name) || [verbs::ATTEMPT_FREE_UNKEPT, verbs::ATTEMPT_PAID_UNKEPT].contains(&verb.name);
        assert_eq!(verb.answer_not_kept, unkept, "{} and its kept answer", verb.name);
    }
    // A pack's own job goes with no ask only when its verb is not one-way.
    for job in &d.jobs {
        let verb = d.verbs.iter().find(|verb| verb.name == job.name).expect("a job is also a verb");
        assert!(!matches!(verb.access, Access::Write { undo: Undo::OneWay, .. }), "the job {} would ask a person at every firing", job.name);
        assert!(d.grant_asked.powers.contains(&job.name));
    }
}

/// The rule of the old `models/walk.rs`, `ends_call`: only a failure of the request itself ends a call.
#[test]
fn only_a_failure_of_the_request_itself_ends_a_call_and_a_cut_after_the_send_is_not_known_and_every_other_class_hands_on() {
    use FailureClass::*;
    let ends: BTreeSet<_> = FailureClass::ALL
        .into_iter()
        .filter(|class| after(*class) == AfterFailure::EndCall)
        .collect();
    assert_eq!(ends, BTreeSet::from([InvalidRequest, ContextExceeded, ContentFiltered, Unsupported]));
    let not_known: Vec<_> = FailureClass::ALL
        .into_iter()
        .filter(|class| after(*class) == AfterFailure::NotKnown)
        .collect();
    assert_eq!(not_known, vec![CutAfterSend]);
    let hands_on = FailureClass::ALL
        .into_iter()
        .filter(|class| after(*class) == AfterFailure::HandOn)
        .count();
    assert_eq!(hands_on, 9, "rate_limited, quota_spent, server_error, timeout, not_sent, route_refused, auth, seat_signed_out, empty");
    let words: BTreeSet<_> = FailureClass::ALL.iter().map(|class| class.word()).collect();
    assert_eq!(words.len(), FailureClass::ALL.len(), "one word for each class");
    assert!(declaration().words.error_words.iter().filter(|word| word.as_str().starts_with("model.failure.")).count() == 14);
}

/// The word of a class stands with the form (`FailureClass::word` of `forms-model-call`, for every pack that meets a
/// class): it is the word this pack names for it.
#[test]
fn the_word_of_every_failure_class_is_the_one_this_pack_names_for_it() {
    use crate::words::failure::*;
    let named = [
        RATE_LIMITED,
        QUOTA_SPENT,
        SERVER_ERROR,
        TIMEOUT,
        NOT_SENT,
        ROUTE_REFUSED,
        AUTH,
        SEAT_SIGNED_OUT,
        EMPTY,
        INVALID_REQUEST,
        CONTEXT_EXCEEDED,
        CONTENT_FILTERED,
        UNSUPPORTED,
        CUT_AFTER_SEND,
    ];
    assert_eq!(FailureClass::ALL.map(FailureClass::word), named);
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
    Terminal { finish: Finish::Other { name: "pause".to_string() }, usage: Some(usage), model_answered: Some("a-model".to_string()), partial: None }
}

proptest! {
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

// Only a word of the Gate from BEFORE the filler's entry proves that nothing left and hands on to a next offer.
// Every other refusal of a fill is an end that is not known: a word of the filler's own, `secret.answer_withheld`
// (it comes after the provider was reached), a read whose end is not known, a word this build does not know.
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

// A remove restores no row a put replaced, so neither verb names the other as its undo; no verb marks a probe as
// out (a member could reserve a recovering offer with it); the paid attempt verbs stay declared with their money.
#[test]
fn the_put_and_remove_verbs_state_no_undo_and_no_verb_reserves_a_probe_and_the_paid_attempts_stay_declared_with_their_money() {
    let declared = crate::declaration();
    let rows: Vec<_> = declared.verbs.iter().filter(|verb| verb.name.as_str().ends_with(".put") || verb.name.as_str().ends_with(".remove")).collect();
    assert_eq!(rows.len(), 8);
    assert!(rows.iter().all(|verb| matches!(&verb.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::Unstated, .. })), "a put or a remove names an undo");
    assert!(declared.verbs.iter().all(|verb| !verb.name.as_str().contains("probe")), "a verb marks a probe");
    assert!(declared.words.role_presets.iter().all(|preset| preset.powers.iter().all(|power| declared.verbs.iter().any(|verb| &verb.name == power))), "a preset names a verb that is not declared");
    for paid in [crate::verbs::ATTEMPT_PAID, crate::verbs::ATTEMPT_PAID_UNKEPT] {
        assert!(declared.verbs.iter().any(|verb| verb.name == paid && verb.money.is_some()), "{paid} is declared with its money");
    }
    assert!(declared.words.error_words.contains(&crate::words::PAID_NOT_CARRIED));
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

// A schema is held in full or not at all: nested types, enums, required keys, the entries of an array and the keys
// a schema does not admit are checked at every depth, and a schema with a keyword that is not checked has a fault.
#[test]
fn a_reply_is_held_to_its_schema_at_every_depth_and_a_schema_with_a_keyword_that_is_not_checked_or_nested_too_deep_has_a_fault() {
    use crate::forms::Part;
    use crate::schema_fit::{DEPTH, fault, fits};
    let schema = r#"{"type": "object", "required": ["title", "item"], "additionalProperties": false, "properties": {"title": {"type": "string"}, "item": {"type": "object", "required": ["kind"], "properties": {"kind": {"enum": ["a", "b"]}, "sizes": {"type": "array", "items": {"type": "integer"}}}}}}"#;
    let reply = |text: &str| vec![Part::Text { text: text.to_string(), signature: None }];
    assert_eq!(fault(schema), None);
    assert!(fits(schema, &reply(r#"{"title": "a title", "item": {"kind": "a", "sizes": [1, 2]}}"#)));
    assert!(!fits(schema, &reply(r#"{"title": 5, "item": {"kind": "a"}}"#)), "a number where the schema names a string");
    assert!(!fits(schema, &reply(r#"{"title": "t", "item": {"kind": "c"}}"#)), "a nested value outside its enum");
    assert!(!fits(schema, &reply(r#"{"title": "t", "item": {}}"#)), "a nested required key is missing");
    assert!(!fits(schema, &reply(r#"{"title": "t", "item": {"kind": "a", "sizes": [1, "two"]}}"#)), "an entry of the wrong type");
    assert!(!fits(schema, &reply(r#"{"title": "t", "item": {"kind": "a"}, "more": 1}"#)), "a key the schema does not admit");
    assert!(!fits("not json", &reply("{}")), "a schema that does not read fits no reply");
    for faulty in ["not json", "[1]", r#"{"type": "object", "minProperties": 1}"#, r#"{"properties": {"a": {"pattern": "x"}}}"#, r#"{"type": "text"}"#, r#"{"required": [1]}"#] {
        assert!(fault(faulty).is_some(), "{faulty}");
        assert!(!fits(faulty, &reply("{}")), "a schema with a fault fits no reply: {faulty}");
    }
    let nested = |depth: usize| format!("{}{{}}{}", r#"{"items": "#.repeat(depth), "}".repeat(depth));
    assert_eq!((fault(&nested(DEPTH - 1)), fault(&nested(DEPTH)).is_some()), (None, true), "the ceiling of a schema's depth");
}

// The re-ask after a reply that does not fit its schema, as a pure rule: only over a route attested as no third
// party's, at most the Setting's count in all. With no attested route (today, need G35) nothing is asked again.
#[test]
fn a_reply_that_does_not_fit_is_asked_again_only_over_a_route_attested_as_no_third_partys_and_at_most_the_settings_count() {
    use crate::forms::Locality;
    use crate::schema_fit::asks_again;
    assert!(asks_again(Some(Locality::OnDevice), 1, 3) && asks_again(Some(Locality::OwnServer), 2, 3));
    assert!(!asks_again(Some(Locality::OnDevice), 3, 3), "at most the count in all");
    assert!(!asks_again(Some(Locality::ThirdParty), 1, 3) && !asks_again(None, 1, 3), "a third party's, and a route nobody attests");
}

// The old raw-control admission as a rule: every raw spelling of a tool needs tool calling, every raw spelling of a
// JSON reply needs the JSON response ability, a reply format of plain text needs nothing, and a request names for
// its filler exactly the spellings its model's limits admit.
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

// The copies other packs hold of `Unable` read this pack's answers by position: eleven variants, in this order, and
// a new one only at the end. An offer's mark is left out of its bytes when it is not set.
#[test]
fn unable_has_eleven_variants_in_the_published_order_and_an_offer_that_is_not_marked_as_an_outside_agent_has_the_bytes_it_had_before_the_field() {
    use crate::forms::{CallKind, CooldownWhy, FailureClass, Offer, OfferRow, PaidBy, Unable};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::{Draft, RowKey};
    let all = [Unable::NotInCatalogue, Unable::KindNotServed, Unable::Cooling { until: Moment(0), why: CooldownWhy::RateWindow }, Unable::NotReadyHere, Unable::OutsideCallersModels, Unable::Retired, Unable::Unpaid, Unable::Failed(FailureClass::RateLimited), Unable::PaidNotCarried, Unable::AnswerKept, Unable::OutsideAgent];
    let positions: Vec<u8> = all.iter().map(|why| postcard::to_allocvec(why).expect("plain data")[0]).collect();
    assert_eq!(positions, (0..11).collect::<Vec<u8>>());
    let offer = Offer { name: "o".into(), model: "fam/m".into(), provider: "p".into(), wire_model: "m".into(), kinds: vec![CallKind::Generate], paid: PaidBy::Free };
    let before = postcard::to_allocvec(&("o", "fam/m", "p", "m", vec![CallKind::Generate], PaidBy::Free)).expect("plain data");
    // `Offer` keeps the six fields other packs write in full; the mark is the last field of the row's own form.
    assert_eq!(postcard::to_allocvec(&offer).expect("plain data"), before);
    let row = |outside_agent| OfferRow {
        name: "o".into(),
        model: "fam/m".into(),
        provider: "p".into(),
        wire_model: "m".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
        outside_agent,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    };
    assert_eq!(postcard::to_allocvec(&row(false)).expect("plain data"), before, "a row that is not marked has the bytes of its offer");
    let marked = postcard::to_allocvec(&row(true)).expect("plain data");
    assert_eq!(marked, [before.as_slice(), &[1]].concat());
    assert_eq!(postcard::from_bytes::<OfferRow>(&marked).expect("the marked form reads"), row(true));
    assert_eq!(row(true).offer(), offer);
    // STORED, a row names its fields: a row that is not marked is stored as its offer is, and reads as either form.
    let stored = |outside_agent| Draft::in_form(RowKey::new(crate::kinds::OFFER, b"o".to_vec()), crate::kinds::OFFER, Place::whole_world(Id::of(Purpose::new("model-routing.tests"), &[b"home"])), &row(outside_agent)).expect("the row").body;
    let as_its_offer = Draft::in_form(RowKey::new(crate::kinds::OFFER, b"o".to_vec()), crate::kinds::OFFER, Place::whole_world(Id::of(Purpose::new("model-routing.tests"), &[b"home"])), &offer).expect("the row").body;
    assert_eq!(stored(false), as_its_offer, "the stored bytes of a row with no mark are those of the six-field offer");
    assert_ne!(stored(true), as_its_offer);
}

/// A prefix an Owner may state on an offer: none, one a model was trained on, or any words.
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
    // The law of the bytes of an offer's row that states no body field, for every mark and every two prefixes. By
    // place it is its offer, its offer and the mark, or its offer, the mark and BOTH prefixes, so a prefix is never
    // read as the other one or as the mark; bytes that end inside a prefix, and a byte after both, are refused. By
    // name (stored, or as JSON) it reads back whole, and JSON leaves out each field that is not set.
    #[test]
    fn an_offers_row_reads_back_from_exactly_one_of_three_lengths_and_no_prefix_is_read_as_another_field(
        outside_agent: bool,
        question_prefix in a_prefix("query: "),
        document_prefix in a_prefix("passage: "),
        after: u8,
    ) {
        use crate::forms::{CallKind, Offer, OfferRow, PaidBy};
        use core_pack_api::rows::form;
        let offer = Offer {
            name: "o".into(),
            model: "fam/m".into(),
            provider: "p".into(),
            wire_model: "m".into(),
            kinds: vec![CallKind::Embed],
            paid: PaidBy::Free,
        };
        let row = OfferRow {
            name: offer.name.clone(),
            model: offer.model.clone(),
            provider: offer.provider.clone(),
            wire_model: offer.wire_model.clone(),
            kinds: offer.kinds.clone(),
            paid: offer.paid,
            outside_agent,
            question_prefix,
            document_prefix,
            question_fields: BTreeMap::new(),
            document_fields: BTreeMap::new(),
        };
        let prefixed = !(row.question_prefix.is_empty() && row.document_prefix.is_empty());
        let its_offer = postcard::to_allocvec(&offer).unwrap();
        let tail = match (prefixed, outside_agent) {
            (false, false) => Vec::new(),
            (false, true) => vec![1],
            (true, mark) => {
                postcard::to_allocvec(&(mark, &row.question_prefix, &row.document_prefix)).unwrap()
            }
        };
        let bytes = postcard::to_allocvec(&row).unwrap();
        prop_assert_eq!(&bytes, &[its_offer.as_slice(), &tail].concat());
        let read = |bytes: &[u8]| postcard::from_bytes::<OfferRow>(bytes);
        prop_assert_eq!(&read(&bytes).unwrap(), &row);
        if prefixed {
            prop_assert!(read(&[bytes.as_slice(), &[after]].concat()).is_err());
            for end in its_offer.len() + 2..bytes.len() {
                prop_assert!(read(&bytes[..end]).is_err(), "cut to {} of {}", end, bytes.len());
            }
        }

        let stored = form::encode(&row).unwrap();
        prop_assert_eq!(&form::decode::<OfferRow>(&stored).unwrap(), &row);
        let json = serde_json::to_value(&row).unwrap();
        let named = |field| json.get(field).is_some();
        prop_assert_eq!(named("outside_agent"), outside_agent);
        prop_assert_eq!(named("question_prefix"), !row.question_prefix.is_empty());
        prop_assert_eq!(named("document_prefix"), !row.document_prefix.is_empty());
        prop_assert_eq!(&serde_json::from_value::<OfferRow>(json).unwrap(), &row);
    }

    // The fourth length. A row that states a body field for either role is, by place, all eleven fields whatever its
    // mark and its prefixes are: neither set is read as the other one or as a prefix, and bytes that end inside a
    // set, or go on after both, are refused. A row that states none has the bytes it had before a row could state
    // one, stored as well: nine names when it has a prefix, eleven only with a body field. JSON leaves out a set that
    // is empty.
    #[test]
    fn an_offers_row_with_a_body_field_is_all_eleven_fields_and_one_with_none_keeps_the_bytes_it_had(
        mark: bool,
        prefixes in (a_prefix("query: "), a_prefix("passage: ")),
        fields in (some_body_fields(), some_body_fields()),
        after: u8,
    ) {
        use crate::forms::{CallKind, OfferRow, PaidBy};
        use core_pack_api::rows::form;
        use serde_json::json;
        let row = OfferRow {
            name: "o".into(),
            model: "fam/m".into(),
            provider: "p".into(),
            wire_model: "m".into(),
            kinds: vec![CallKind::Embed],
            paid: PaidBy::Free,
            outside_agent: mark,
            question_prefix: prefixes.0.clone(),
            document_prefix: prefixes.1.clone(),
            question_fields: fields.0.clone(),
            document_fields: fields.1.clone(),
        };
        let prefixed = !(prefixes.0.is_empty() && prefixes.1.is_empty());
        let fielded = !(fields.0.is_empty() && fields.1.is_empty());
        let offer = ("o", "fam/m", "p", "m", row.kinds.as_slice(), PaidBy::Free);
        let lengths = [
            postcard::to_allocvec(&offer).unwrap(),
            postcard::to_allocvec(&(offer, mark)).unwrap(),
            postcard::to_allocvec(&(offer, mark, &prefixes)).unwrap(),
            postcard::to_allocvec(&(offer, mark, &prefixes, &fields)).unwrap(),
        ];
        let its_own = match (fielded, prefixed, mark) {
            (true, _, _) => 3,
            (false, true, _) => 2,
            (false, false, true) => 1,
            (false, false, false) => 0,
        };
        let bytes = postcard::to_allocvec(&row).unwrap();
        prop_assert_eq!(&bytes, &lengths[its_own]);
        let read = |bytes: &[u8]| postcard::from_bytes::<OfferRow>(bytes);
        prop_assert_eq!(&read(&bytes).unwrap(), &row);
        if fielded {
            prop_assert!(read(&[bytes.as_slice(), &[after]].concat()).is_err());
            for end in lengths[2].len() + 1..bytes.len() {
                prop_assert!(read(&bytes[..end]).is_err(), "cut to {} of {}", end, bytes.len());
            }
        }

        let stored = form::encode(&row).unwrap();
        prop_assert_eq!(&form::decode::<OfferRow>(&stored).unwrap(), &row);
        let mut names = json!({
            "name": "o",
            "model": "fam/m",
            "provider": "p",
            "wire_model": "m",
            "kinds": ["Embed"],
            "paid": "Free",
            "outside_agent": mark,
            "question_prefix": prefixes.0,
            "document_prefix": prefixes.1,
        });
        if fielded {
            names["question_fields"] = json!(fields.0);
            names["document_fields"] = json!(fields.1);
        }
        if fielded || prefixed {
            prop_assert_eq!(&stored, &form::encode(&names).unwrap());
        }
        let json = serde_json::to_value(&row).unwrap();
        prop_assert_eq!(json.get("question_fields").is_some(), !fields.0.is_empty());
        prop_assert_eq!(json.get("document_fields").is_some(), !fields.1.is_empty());
        prop_assert_eq!(&serde_json::from_value::<OfferRow>(json).unwrap(), &row);
    }
}

// Need N4: the Gate refuses a WHOLE act whose model name is blank or over its bound (`gate.model_name_out_of_bounds`).
// A served answer must never be lost to that: a catalogue id a receipt cannot carry names nothing. The name the
// provider said never reaches a receipt (the doors: `made_with::a_filler_that_says_another_model_answered_is_served_its_receipts_name_the_catalogues_model_alone_…`
// and, where it matters, `made_with::an_unkept_call_whose_filler_says_a_key_shaped_name_answered_is_done_…`).
#[test]
fn a_served_answer_names_the_catalogues_model_only_when_a_receipt_can_carry_it() {
    use core_pack_api::Answer;
    use core_pack_api::body::MODEL_NAME_BYTES;
    let named = |model: &str| crate::body::served_by(Answer::default(), model).served_by_model;
    assert_eq!(named("fam/m@1"), Some(("fam/m@1".to_string(), None)));
    for unfit in [String::new(), " ".to_string(), "m".repeat(MODEL_NAME_BYTES + 1)] {
        assert_eq!(named(&unfit), None, "a model id a receipt cannot carry names nothing, and the answer stands");
    }
}

proptest! {
    /// G109 law: only canonical `127.0.0.1:<port>` and `[::1]:<port>` with non-zero port are
    /// literal loopback endpoints; port 0, leading zeros, other IPv4/IPv6 addresses, and DNS
    /// names are always refused.
    #[test]
    fn literal_loopback_endpoint_law(
        port in 1u16..=u16::MAX,
        ipv4 in any::<[u8; 4]>(),
        ipv6 in any::<[u16; 8]>(),
        label in "[a-z][a-z0-9-]{0,12}",
    ) {
        use crate::forms::is_literal_loopback_endpoint;

        let v4_ok = format!("127.0.0.1:{port}");
        let v6_ok = format!("[::1]:{port}");
        prop_assert!(is_literal_loopback_endpoint(&v4_ok));
        prop_assert!(is_literal_loopback_endpoint(&v6_ok));
        let v4_zero = format!("127.0.0.1:0{port}");
        let v6_zero = format!("[::1]:0{port}");
        let dns_bare = format!("{label}:{port}");
        let dns_local = format!("{label}.local:{port}");
        prop_assert!(!is_literal_loopback_endpoint(&v4_zero));
        prop_assert!(!is_literal_loopback_endpoint(&v6_zero));
        prop_assert!(!is_literal_loopback_endpoint(&dns_bare));
        prop_assert!(!is_literal_loopback_endpoint(&dns_local));
        if ipv4 != [127, 0, 0, 1] {
            let other = format!("{}.{}.{}.{}:{port}", ipv4[0], ipv4[1], ipv4[2], ipv4[3]);
            prop_assert!(!is_literal_loopback_endpoint(&other));
        }
        if ipv6 != [0, 0, 0, 0, 0, 0, 0, 1] {
            let addr = core::net::Ipv6Addr::from(ipv6);
            let other_v6 = format!("[{addr}]:{port}");
            prop_assert!(!is_literal_loopback_endpoint(&other_v6));
        }
    }

    /// G109 law: any non-OnDevice offer in a binding makes `served_on_this_machine_only` false,
    /// and any sensitivity band above `UNSTAMPED` is refused by `may_hand_to_model` on every
    /// route.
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

        if band > level::UNSTAMPED {
            prop_assert!(!may_hand_to_model(band, home));
        } else if band == level::PUBLIC {
            prop_assert!(may_hand_to_model(band, home));
        } else {
            prop_assert_eq!(may_hand_to_model(band, home), home);
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.10.0 77fcb3d4b5c7efc2c6a42850ad47f8d8c5e4d9294d3bbae35088041a9e9a18f1");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
