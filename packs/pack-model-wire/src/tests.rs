//! The declarations and the pure parts, on their own.

use crate::forms::{CallKind, DETAIL_MAX_BYTES, Failure, FailureClass, RESETS_MAX, SpentKind};
use crate::{Wire, bounded, call_kinds, codecs, declaration, declarations, requests};
use core_pack_api::decls::secret::RequestClass;
use proptest::prelude::*;

#[test]
fn every_wire_declares_a_pinned_pack_whose_names_sit_under_its_own() {
    assert_eq!(declarations().len(), Wire::ALL.len());
    for d in declarations() {
        let wire = Wire::of_pack(&d.name).expect("a wire's pack");
        assert_eq!(d.pin(), declaration(wire).pin(), "the pin of {} is stable", d.name);
        for verb in &d.verbs {
            assert!(verb.name.is_under(&d.name), "{} sits under {}", verb.name, d.name);
        }
        for key in &d.keys {
            assert!(key.name.is_under(&d.name), "{} sits under {}", key.name, d.name);
        }
    }
}

#[test]
fn a_wire_offers_an_operation_for_each_class_of_its_requests_and_no_other() {
    for wire in Wire::ALL {
        let d = declaration(wire);
        let table = requests(wire);
        let operations: Vec<String> = d.ports_offered.iter().flat_map(|port| port.operations.iter().map(|op| op.name.as_str().to_string())).collect();
        for (class, last) in [(RequestClass::Read, "read"), (RequestClass::Send, "send"), (RequestClass::Destructive, "delete")] {
            let has = table.shapes.iter().any(|shape| shape.class == class);
            assert_eq!(operations.contains(&format!("{}.provider.{last}", wire.pack().as_str())), has, "{wire:?} {last}");
        }
        assert!(table.shapes.iter().all(|shape| shape.class != RequestClass::Pay), "no row is class pay");
    }
}

#[test]
fn the_hosted_speech_wire_alone_declares_the_cloner_and_only_its_delete_entry_names_the_delete_operation() {
    for wire in Wire::ALL {
        let d = declaration(wire);
        assert_eq!(d.ports_filled.iter().any(|port| port.as_str() == "agentvoice.cloner"), wire == Wire::SpeechHosted);
    }
    let table = requests(Wire::SpeechHosted);
    let deletes: Vec<_> = table.shapes.iter().filter(|shape| shape.method == "DELETE").collect();
    assert_eq!(deletes.len(), 2, "one DELETE row for each provider that clones a voice");
    assert!(deletes.iter().all(|shape| shape.class == RequestClass::Destructive));
    assert!(table.shapes.iter().filter(|shape| shape.class == RequestClass::Destructive).all(|shape| shape.method == "DELETE"), "no other row is destructive");
    // The delete entry reaches the provider through the delete operation and no other; make and look do not reach it.
    let d = declaration(Wire::SpeechHosted);
    let delete_operation = crate::declaration::operation(Wire::SpeechHosted, crate::ports::OP_DELETE);
    for verb in &d.verbs {
        let reaches_delete = verb.ports.iter().any(|call| call.operation == delete_operation);
        assert_eq!(reaches_delete, verb.name == Wire::SpeechHosted.name("clone_delete"), "{}", verb.name);
    }
    let delete = d.verbs.iter().find(|verb| verb.name == Wire::SpeechHosted.name("clone_delete")).expect("the delete entry");
    assert_eq!(delete.ports.len(), 1, "the delete entry calls the delete operation only");
}

/// The names file of `agent-voices` (its change MW-17): the make is an outbound send that cannot be undone, the look a
/// read, the delete a delete of items that cannot be undone (the class of `agentvoice.target.drop`).
#[test]
fn the_cloners_entries_declare_the_class_and_undo_the_offerers_page_states() {
    use core_pack_api::{Access, Undo};
    let d = declaration(Wire::SpeechHosted);
    let access = |last: &str| d.verbs.iter().find(|verb| verb.name == Wire::SpeechHosted.name(last)).map(|verb| verb.access.clone()).expect("the entry");
    let write = |class: core_pack_api::base::register::Name| Access::Write { class, undo: Undo::OneWay };
    assert_eq!(access("clone_make"), write(core_pack_api::base::register::Name::new("checkin.class.outbound_send")));
    assert_eq!(access("clone_look"), Access::Read);
    assert_eq!(access("clone_delete"), write(core_pack_api::base::register::Name::new("checkin.class.delete_items")));
    // The provider's copy of a cloned voice is the only one: the delete declares the loss it is; the others none.
    let losses = |last: &str| d.verbs.iter().find(|verb| verb.name == Wire::SpeechHosted.name(last)).map(|verb| verb.losses.clone()).expect("the entry");
    assert_eq!((losses("clone_make"), losses("clone_look"), losses("clone_delete")), (Vec::new(), Vec::new(), vec![core_pack_api::decls::setting::Loss::DataWithNoCopy]));
}

#[test]
fn every_kind_a_wire_carries_has_a_codec_and_every_codec_name_is_one_wires() {
    let mut seen = std::collections::BTreeSet::new();
    for wire in Wire::ALL {
        assert!(!call_kinds(wire).is_empty() && !codecs(wire).is_empty());
        for codec in codecs(wire) {
            assert!(seen.insert(*codec), "{codec} is named by one wire only");
        }
    }
    assert!(call_kinds(Wire::Chat).contains(&CallKind::Generate));
}

/// A codec name is published only for a call `serve` can build: a video is a job of several requests (a submit, reads
/// until it is done, a fetch) that no wire carries yet, so no wire names a video codec, and a request that names
/// one ends as `unsupported` at the check before anything is built.
#[test]
fn no_wire_names_a_video_codec() {
    for wire in Wire::ALL {
        assert!(codecs(wire).iter().all(|codec| !codec.ends_with(".video")), "{wire:?} names a video codec and carries no video");
    }
}

/// Old `provider_finish_reason`, and the port's names (`Finish::of_provider`): a provider's own finish reason that
/// begins with an engine-authored prefix is stored behind `provider:` by EVERY codec, so no reader takes it as
/// authored; any other provider string stays as the provider sent it.
#[test]
fn a_providers_finish_reason_with_an_authored_prefix_is_stored_behind_provider_by_every_codec() {
    use crate::forms::Finish;
    use serde_json::json;
    let other = |name: &str| Finish::Other { name: name.to_string() };
    let chat = |reason: &str| crate::chat::parse_response(&json!({ "choices": [{ "index": 0, "message": { "role": "assistant", "content": "hi" }, "finish_reason": reason }] }), 0).expect("decodes").1.finish;
    let messages = |reason: &str| crate::messages::parse_response(&json!({ "content": [{ "type": "text", "text": "hi" }], "stop_reason": reason })).expect("decodes").1.finish;
    let gemini = |reason: &str| crate::gemini::parse_response(json!({ "candidates": [{ "content": { "parts": [{ "text": "hi" }] }, "finishReason": reason }] })).expect("decodes").1.finish;
    for (name, finish) in [("chat", &chat as &dyn Fn(&str) -> Finish), ("messages", &messages), ("gemini", &gemini)] {
        assert_eq!(finish("authored:x"), other("provider:authored:x"), "{name}");
        assert_eq!(finish("fallback:y"), other("provider:fallback:y"), "{name}");
        assert_eq!(finish("pause_turn"), other("pause_turn"), "{name}");
    }
}

/// The order of the closed list is the names file's: postcard numbers the variants from 0 in that order.
#[test]
fn the_failure_classes_encode_in_the_order_of_the_names_file() {
    let order = FailureClass::ALL_FOR_TESTS;
    for (number, class) in order.into_iter().enumerate() {
        assert_eq!(postcard::to_allocvec(&class).expect("plain data"), vec![number as u8]);
    }
}

proptest! {
    /// A failure as the port carries it: a detail of at most 200 bytes that is a prefix of the provider's, cut at a
    /// character's edge; at most 8 reset moments, the earliest, in order; a spent kind only on a spent quota.
    #[test]
    fn a_failure_is_bounded_as_the_port_carries_it(detail in "\\PC{0,300}", resets in proptest::collection::vec(any::<u64>(), 0..20), class in 0usize..14) {
        let class = crate::forms::FailureClass::ALL_FOR_TESTS[class];
        let failure = bounded(Failure { class, retry_after_secs: None, resets_at: resets.clone(), spent: Some(SpentKind::Window), detail: detail.clone() });
        prop_assert!(failure.detail.len() <= DETAIL_MAX_BYTES);
        prop_assert!(detail.starts_with(&failure.detail));
        prop_assert!(detail.len() <= DETAIL_MAX_BYTES || failure.detail.len() + 4 > DETAIL_MAX_BYTES);
        prop_assert!(failure.resets_at.len() <= RESETS_MAX);
        prop_assert!(failure.resets_at.windows(2).all(|pair| pair[0] < pair[1]));
        let mut earliest = resets;
        earliest.sort_unstable();
        earliest.dedup();
        earliest.truncate(RESETS_MAX);
        prop_assert_eq!(&failure.resets_at, &earliest);
        prop_assert_eq!(failure.spent.is_some(), class == FailureClass::QuotaSpent);
    }
}

mod gemini_image_answer {
    use crate::forms::{FailureClass, ImageContent, Part};
    use crate::media::gemini_image_answer;
    use proptest::prelude::*;
    use serde_json::{Value, json};

    /// One part of a candidate: an image (its base64), a text, or a thought.
    #[derive(Clone, Debug)]
    enum Given {
        Image(Vec<u8>),
        Text(String),
        Thought(String),
    }

    fn given() -> impl Strategy<Value = Given> {
        prop_oneof![
            proptest::collection::vec(any::<u8>(), 0..8).prop_map(Given::Image),
            "[ a-z]{0,6}".prop_map(Given::Text),
            "[a-z]{1,6}".prop_map(Given::Thought),
        ]
    }

    fn encoded(bytes: &[u8]) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    fn part(given: &Given) -> Value {
        match given {
            Given::Image(bytes) => json!({ "inlineData": { "mimeType": "image/png", "data": encoded(bytes) } }),
            Given::Text(text) => json!({ "text": text }),
            Given::Thought(text) => json!({ "text": text, "thought": true }),
        }
    }

    proptest! {
        /// The images first, in order, then the text written beside them; no thought, no blank text, no empty image.
        #[test]
        fn the_images_come_first_then_the_text_and_no_thought_is_shown(parts in proptest::collection::vec(given(), 0..8)) {
            let body = json!({ "candidates": [{ "content": { "parts": parts.iter().map(part).collect::<Vec<_>>() } }] });
            let images: Vec<Part> = parts.iter().filter_map(|given| match given {
                Given::Image(bytes) if !bytes.is_empty() => Some(Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: encoded(bytes) } }),
                _ => None,
            }).collect();
            let texts: Vec<Part> = parts.iter().filter_map(|given| match given {
                Given::Text(text) if !text.trim().is_empty() => Some(Part::Text { text: text.clone(), signature: None }),
                _ => None,
            }).collect();
            match gemini_image_answer(&body) {
                Ok((shown, _)) => {
                    prop_assert!(!images.is_empty());
                    prop_assert_eq!(shown, images.into_iter().chain(texts).collect::<Vec<_>>());
                }
                Err(failure) => {
                    prop_assert!(images.is_empty());
                    prop_assert_eq!(failure.class, FailureClass::Empty);
                }
            }
        }
    }

    #[test]
    fn no_image_with_a_filtered_reason_is_content_filtered_and_without_one_is_empty() {
        let filtered = json!({ "candidates": [{ "finishReason": "IMAGE_SAFETY", "content": { "parts": [{ "text": "no" }] } }] });
        assert_eq!(gemini_image_answer(&filtered).unwrap_err().class, FailureClass::ContentFiltered);
        let blocked = json!({ "promptFeedback": { "blockReason": "OTHER" } });
        assert_eq!(gemini_image_answer(&blocked).unwrap_err().class, FailureClass::ContentFiltered);
        assert_eq!(gemini_image_answer(&json!({ "candidates": [] })).unwrap_err().class, FailureClass::Empty);
    }

    #[test]
    fn the_usage_is_what_the_provider_reported_and_none_when_it_reported_none() {
        let image = json!({ "inlineData": { "mimeType": "image/png", "data": encoded(b"png") } });
        let without = json!({ "candidates": [{ "content": { "parts": [image.clone()] } }] });
        assert_eq!(gemini_image_answer(&without).expect("an image").1.usage, None);
        let with = json!({ "candidates": [{ "content": { "parts": [image] } }], "modelVersion": "stand-in-image-1",
            "usageMetadata": { "promptTokenCount": 7, "candidatesTokenCount": 5, "thoughtsTokenCount": 2 } });
        let terminal = gemini_image_answer(&with).expect("an image").1;
        let usage = terminal.usage.expect("reported");
        assert_eq!((usage.input.total, usage.output.total, usage.output.text, usage.output.reasoning), (7, 7, 5, 2));
        assert_eq!(terminal.model_answered.as_deref(), Some("stand-in-image-1"));
    }

    #[test]
    fn image_data_that_is_not_base64_ends_the_answer_as_empty() {
        let body = json!({ "candidates": [{ "content": { "parts": [{ "inlineData": { "mimeType": "image/png", "data": "not base64!" } }] } }] });
        assert_eq!(gemini_image_answer(&body).unwrap_err().class, FailureClass::Empty);
    }
}

mod openai_image_answer {
    use crate::forms::{FailureClass, ImageContent, Part};
    use crate::media::openai_image_answer;
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    fn fields(format: Option<&str>) -> BTreeMap<String, Value> {
        format.map(|format| BTreeMap::from([("output_format".to_string(), json!(format))])).unwrap_or_default()
    }

    #[test]
    fn one_image_is_shown_as_the_type_its_format_asked_for_and_png_when_none() {
        let body = || json!({ "created": 1, "data": [{ "b64_json": "cG5n", "revised_prompt": "x" }] });
        let (parts, terminal) = openai_image_answer(body(), &fields(None)).expect("an image");
        assert_eq!(parts, vec![Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: "cG5n".into() } }]);
        assert_eq!(terminal.usage, None, "no usage is guessed");
        let (parts, _) = openai_image_answer(body(), &fields(Some("webp"))).expect("an image");
        assert!(matches!(&parts[0], Part::Image { media_type, .. } if media_type == "image/webp"));
        assert_eq!(openai_image_answer(body(), &fields(Some("gif"))).unwrap_err().class, FailureClass::InvalidRequest);
    }

    #[test]
    fn an_answer_without_exactly_one_whole_image_is_empty() {
        for body in [
            json!({ "data": [] }),
            json!({ "data": [{ "b64_json": "cG5n" }, { "b64_json": "cG5n" }] }),
            json!({ "data": [{ "url": "https://images.example.com/1.png" }] }),
            json!({ "data": [{ "b64_json": "" }] }),
            json!({ "data": [{ "b64_json": "not base64!" }] }),
            json!([]),
        ] {
            assert_eq!(openai_image_answer(body.clone(), &fields(None)).unwrap_err().class, FailureClass::Empty, "{body}");
        }
    }
}

mod capabilities {
    use crate::capabilities::admit;
    use crate::forms::{CallKind, FailureClass, ImageContent, Message, ModelLimits, Part, ResponseFormat, Role, Route, SlotRequest, ToolSpec};
    use std::collections::BTreeMap;

    fn request(parts: Vec<Part>, tools: Vec<ToolSpec>) -> SlotRequest {
        let route = Route { provider: "p".into(), codec: "openai.chat".into(), host: None, base_path: "/v1".into(), login: None };
        SlotRequest { kind: CallKind::Generate, model: "m".into(), route, messages: vec![Message { role: Role::User, parts }], tools, params: BTreeMap::new(), provider_options: BTreeMap::new(), schema: None, deadline: None, limits: crate::forms::ModelLimits::not_stated(), voice: None, raw_controls: Vec::new() }
    }

    fn wav(media_type: &str) -> Option<&'static str> {
        (media_type == "audio/wav").then_some("wav")
    }

    /// Old `OutputCap::apply` took the body AFTER the caller's raw provider options were laid over it: an option
    /// cannot lift the cap or leave a second spelling of it behind. And the old ceiling was the provider row's own
    /// (`ProviderConfig::max_output_tokens`), sent also when the caller asked none (old `output_cap.rs`, lines 37
    /// to 43): the port carries it as `provider_max_output_tokens`, beside the model's own maximum.
    #[test]
    fn a_raw_option_cannot_lift_the_output_cap_and_the_provider_rows_ceiling_is_sent_when_none_is_asked() {
        use serde_json::{Value, json};
        let body = |built: crate::forms::WireRequest| serde_json::from_slice::<Value>(&built.body).expect("JSON");
        let mut asked = request(vec![Part::Text { text: "hi".into(), signature: None }], Vec::new());
        asked.params.insert("max_output_tokens".into(), "100".into());
        asked.provider_options.insert("openai".into(), r#"{"max_tokens":99999,"max_completion_tokens":50000}"#.into());
        asked.provider_options.insert("anthropic".into(), r#"{"max_tokens":99999}"#.into());
        let limits = ModelLimits::not_stated();
        let chat = body(crate::chat::build_request(&asked, &limits, false).expect("chat"));
        assert_eq!((chat["max_tokens"].clone(), chat.get("max_completion_tokens")), (json!(100), None), "{chat}");
        let messages = body(crate::messages::build_request(&asked, &limits, 4096, false).expect("messages"));
        assert_eq!(messages["max_tokens"], json!(100), "{messages}");
        let responses = body(crate::responses::build_turn(&asked, &limits, &crate::responses::ResponsesChain::default(), false, false).expect("responses").request);
        assert_eq!((responses["max_output_tokens"].clone(), responses.get("max_tokens"), responses.get("max_completion_tokens")), (json!(100), None, None), "{responses}");

        // The provider row's ceiling: sent when none is asked, the lower of it and what is asked, under the model's own.
        let row = |provider: u64, model: u64| ModelLimits { provider_max_output_tokens: provider, max_output_tokens: model, ..ModelLimits::not_stated() };
        let caps = |params: &[(&str, &str)], limits: &ModelLimits| -> [Value; 4] {
            let mut asked = request(vec![Part::Text { text: "hi".into(), signature: None }], Vec::new());
            asked.params = params.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect();
            let chat = body(crate::chat::build_request(&asked, limits, false).expect("chat"));
            let messages = body(crate::messages::build_request(&asked, limits, 9000, false).expect("messages"));
            let gemini = body(crate::gemini::build_request(&asked, limits, false).expect("gemini"));
            let responses = body(crate::responses::build_turn(&asked, limits, &crate::responses::ResponsesChain::default(), false, false).expect("responses").request);
            [chat["max_tokens"].clone(), messages["max_tokens"].clone(), gemini["generationConfig"]["maxOutputTokens"].clone(), responses["max_output_tokens"].clone()]
        };
        assert_eq!(caps(&[], &row(4096, u64::MAX)), [json!(4096), json!(4096), json!(4096), json!(4096)], "none asked: the provider row's ceiling");
        assert_eq!(caps(&[("max_output_tokens", "9000")], &row(4096, u64::MAX)), [json!(4096), json!(4096), json!(4096), json!(4096)]);
        assert_eq!(caps(&[("max_output_tokens", "100")], &row(4096, u64::MAX)), [json!(100), json!(100), json!(100), json!(100)]);
        assert_eq!(caps(&[], &row(4096, 2000)), [json!(2000), json!(2000), json!(2000), json!(2000)], "the lower of the two ceilings");
        assert_eq!(caps(&[], &row(0, 2000))[0], Value::Null, "no provider ceiling and none asked: the chat protocol names none");
    }

    /// Old `admit_raw_controls` and `raw_control_capability` (`crates/oneiron-model/src/llm/catalog.rs`): a raw
    /// spelling of a tool or of a JSON reply, in a parameter or in a provider's options, is forwarded only when the
    /// request admits it (the port's `raw_controls`, written from the model's abilities); any other field passes.
    #[test]
    fn a_raw_spelling_of_a_tool_or_of_a_json_reply_is_refused_unless_the_request_admits_it() {
        let text = || vec![Part::Text { text: "hi".into(), signature: None }];
        let check = |asked: &SlotRequest| admit(asked, &ModelLimits::not_stated(), &ResponseFormat::Text, false, false, wav);
        let mut option = request(text(), Vec::new());
        option.provider_options.insert("openai".into(), r#"{"tool_choice":"auto","seed":7}"#.into());
        let refused = check(&option).unwrap_err();
        assert_eq!((refused.class, refused.detail.as_str()), (FailureClass::Unsupported, "tool_choice"));
        option.raw_controls = vec!["tool_choice".into()];
        assert!(check(&option).is_ok(), "admitted by the request");
        let mut param = request(text(), Vec::new());
        param.params.insert("guided_json".into(), "{}".into());
        assert_eq!(check(&param).unwrap_err().detail, "guided_json");
        param.params = [("response_format".to_string(), r#"{"type":"json_object"}"#.to_string())].into();
        let no_json = ModelLimits { json_response: false, ..ModelLimits::not_stated() };
        assert_eq!(admit(&param, &no_json, &ResponseFormat::Text, false, false, wav).unwrap_err().detail, "response_format", "a format that is not text needs the JSON reply ability");
        assert!(check(&param).is_ok(), "and passes at a model that has it");
        param.params = [("response_format".to_string(), r#"{"type":"text"}"#.to_string()), ("seed".to_string(), "7".to_string())].into();
        assert!(check(&param).is_ok(), "a text format and a field that is no typed control pass");
        // Through a codec: the request is refused before a body is built.
        assert_eq!(crate::chat::build_request(&option_without(&option), &ModelLimits::not_stated(), false).unwrap_err().detail, "tool_choice");
    }

    fn option_without(asked: &SlotRequest) -> SlotRequest {
        SlotRequest { raw_controls: Vec::new(), ..asked.clone() }
    }

    /// The limit headers name the provider's own reset: it is never cut away by dates the body's prose holds (the
    /// body's scan stops at four), a moment both name stands once, and the list keeps the port's bound.
    #[test]
    fn a_reset_the_headers_name_is_kept_beside_four_dates_of_the_body_and_stands_once() {
        use serde_json::json;
        let headers = vec![("anthropic-ratelimit-requests-reset".to_string(), "2026-12-03T00:00:00Z".to_string())];
        let of_header = crate::wire_common::limit_failure(429, &headers, &json!({})).resets_at;
        assert_eq!(of_header.len(), 1);
        let prose = json!({ "error": { "message": "resets 2026-12-02T00:00:00Z 2026-12-02T01:00:00Z 2026-12-02T02:00:00Z 2026-12-02T03:00:00Z" } });
        let both = crate::wire_common::limit_failure(429, &headers, &prose).resets_at;
        assert!(both.contains(&of_header[0]), "the header's reset is kept: {both:?}");
        assert!(both.len() <= crate::forms::RESETS_MAX, "{both:?}");
        let same = json!({ "error": { "message": "resets 2026-12-03T00:00:00Z" } });
        assert_eq!(crate::wire_common::limit_failure(429, &headers, &same).resets_at, of_header, "one moment, named twice, stands once");
    }

    /// Old `OutputCap::apply` (`crates/oneiron-server/src/models/output_cap.rs`), in every codec: every spelling of
    /// the output cap leaves the body and the tightest one asked is written once, as the field the endpoint reads,
    /// held to the ceiling of the offer's model; a number written as `4096.0` or `"4096"` is read. With none
    /// asked, the Messages protocol (which must name one) takes its Setting, held to the same ceiling.
    #[test]
    fn the_output_cap_is_the_tightest_one_asked_held_to_the_models_ceiling_in_every_codec() {
        use serde_json::{Value, json};
        let capped = |ceiling: u64| ModelLimits { max_output_tokens: ceiling, ..ModelLimits::not_stated() };
        let asking = |params: &[(&str, &str)]| {
            let mut asked = request(vec![Part::Text { text: "hi".into(), signature: None }], Vec::new());
            asked.params = params.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect();
            asked
        };
        let body = |built: crate::forms::WireRequest| serde_json::from_slice::<Value>(&built.body).expect("JSON");
        // What each codec writes as its cap, and that no other spelling is left in the body.
        let caps = |asked: &SlotRequest, limits: &ModelLimits| -> [Value; 4] {
            let chat = body(crate::chat::build_request(asked, limits, false).expect("chat"));
            let messages = body(crate::messages::build_request(asked, limits, 4096, false).expect("messages"));
            let gemini = body(crate::gemini::build_request(asked, limits, false).expect("gemini"));
            let responses = body(crate::responses::build_turn(asked, limits, &crate::responses::ResponsesChain::default(), false, false).expect("responses").request);
            assert!(chat.get("max_completion_tokens").is_none() && chat.get("max_output_tokens").is_none(), "{chat}");
            assert!(messages.get("max_completion_tokens").is_none() && messages.get("max_output_tokens").is_none(), "{messages}");
            assert!(gemini["generationConfig"].get("max_completion_tokens").is_none() && gemini["generationConfig"].get("max_tokens").is_none(), "{gemini}");
            assert!(responses.get("max_tokens").is_none() && responses.get("max_completion_tokens").is_none(), "{responses}");
            [chat["max_tokens"].clone(), messages["max_tokens"].clone(), gemini["generationConfig"]["maxOutputTokens"].clone(), responses["max_output_tokens"].clone()]
        };
        let three = asking(&[("max_tokens", "9000"), ("max_completion_tokens", "\"300\""), ("max_output_tokens", "500.0")]);
        assert_eq!(caps(&three, &ModelLimits::not_stated()), [json!(300), json!(300), json!(300), json!(300)], "the tightest of the three spellings");
        assert_eq!(caps(&three, &capped(200)), [json!(200), json!(200), json!(200), json!(200)], "above the ceiling: the ceiling");
        assert_eq!(caps(&asking(&[("max_output_tokens", "9000")]), &capped(8192)), [json!(8192), json!(8192), json!(8192), json!(8192)]);
        assert_eq!(caps(&asking(&[("max_output_tokens", "100")]), &capped(8192)), [json!(100), json!(100), json!(100), json!(100)], "below the ceiling: as asked");
        // None asked: only the Messages protocol names one, its Setting held to the ceiling.
        assert_eq!(caps(&asking(&[]), &ModelLimits::not_stated()), [Value::Null, json!(4096), Value::Null, Value::Null]);
        assert_eq!(caps(&asking(&[]), &capped(1024)), [Value::Null, json!(1024), Value::Null, Value::Null]);
    }

    #[test]
    fn a_request_asks_each_capability_its_parts_need_and_not_stated_limits_admit_all() {
        let image = Part::Image { media_type: "image/png".into(), image: ImageContent::Url { url: "https://images.example.com/1.png".into() } };
        let tool = ToolSpec { name: "t".into(), description: String::new(), input_schema: "{}".into() };
        let asked = request(vec![image, Part::Audio { media_type: "audio/wav".into(), data: String::new() }], vec![tool]);
        assert_eq!(admit(&asked, &ModelLimits::not_stated(), &ResponseFormat::JsonObject, true, true, wav), Ok(()));
        let none = ModelLimits { streaming: false, tool_calling: false, tool_results: false, image_input: false, audio_input: false, json_response: false, reasoning: false, context_tokens: 0, max_output_tokens: 0, prefill: false, reasoning_history: false, provider_max_output_tokens: 0 };
        let failure = admit(&asked, &ModelLimits { tool_calling: true, ..none.clone() }, &ResponseFormat::Text, false, false, wav).unwrap_err();
        assert_eq!((failure.class, failure.detail.as_str()), (FailureClass::Unsupported, "image_input"));
        assert_eq!(admit(&request(Vec::new(), Vec::new()), &none, &ResponseFormat::Text, false, false, wav), Ok(()));
        let ogg = request(vec![Part::Audio { media_type: "audio/ogg".into(), data: String::new() }], Vec::new());
        assert_eq!(admit(&ogg, &ModelLimits::not_stated(), &ResponseFormat::Text, false, false, wav).unwrap_err().class, FailureClass::InvalidRequest);
    }
}

mod embedding_width {
    use crate::media::one_width;
    use proptest::prelude::*;

    proptest! {
        /// One width for every vector: the `dimensions` asked for, else the first one's (old `embed_released`).
        #[test]
        fn every_vector_has_the_width_asked_for_or_the_first_ones(lengths in proptest::collection::vec(0usize..4, 0..5), asked in proptest::option::of(0usize..4)) {
            let vectors: Vec<Vec<f32>> = lengths.iter().map(|len| vec![0.5; *len]).collect();
            let dimensions = asked.map(|width| width.to_string());
            let width = asked.or_else(|| lengths.first().copied());
            let fits = lengths.iter().all(|len| Some(*len) == width);
            prop_assert_eq!(one_width(&vectors, dimensions.as_deref()).is_ok(), fits);
        }
    }
}

/// The forms the spine sends through the crate's one multipart writer: the image edit and the transcription.
mod forms_sent {
    use crate::forms::{CallKind, FailureClass, ImageContent, Message, Part, Role, Route, SlotRequest};
    use crate::media::{OPENAI_EDITS_PATH, OPENAI_GENERATIONS_PATH, TRANSCRIPTIONS_PATH, openai_image_request, transcription_answer, transcription_request};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn request(kind: CallKind, parts: Vec<Part>, params: &[(&str, &str)]) -> SlotRequest {
        let route = Route { provider: "p".into(), codec: "c".into(), host: None, base_path: "/v1".into(), login: None };
        let params: BTreeMap<String, String> = params.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect();
        SlotRequest { kind, model: "stand-in-model".into(), route, messages: vec![Message { role: Role::User, parts }], tools: Vec::new(), params, provider_options: BTreeMap::new(), schema: None, deadline: None, limits: crate::forms::ModelLimits::not_stated(), voice: None, raw_controls: Vec::new() }
    }

    fn text(words: &str) -> Part {
        Part::Text { text: words.into(), signature: None }
    }

    fn image(media_type: &str, bytes: &[u8]) -> Part {
        Part::Image { media_type: media_type.into(), image: ImageContent::Base64 { data: STANDARD.encode(bytes) } }
    }

    /// Old `tts/hosted.rs` `build` and `tts/openai_compat.rs` `prepare_speech`: a Speak call is text only (another
    /// part is refused, never dropped); its script is the text parts joined by blank lines; ONE voice, the typed
    /// one or a raw `voice` param, never both; the other params ride beside the fixed fields and one that names a
    /// fixed field is refused; the OpenAI protocol defaults to the voice `alloy` and to MP3.
    #[test]
    fn a_speak_call_is_text_only_joined_by_blank_lines_in_one_voice_with_its_params_beside_the_fixed_fields() {
        use crate::speech_hosted::{HostedWire, parse_encoded_speech, speech_request};
        let body = |request: &crate::forms::WireRequest| serde_json::from_slice::<serde_json::Value>(&request.body).unwrap();
        let mut voiced = request(CallKind::Speak, vec![text("One."), text("Two.")], &[("speed", "1.25")]);
        voiced.voice = Some("stand-in-voice".into());
        let cartesia = speech_request(HostedWire::Cartesia, &voiced).unwrap();
        assert_eq!((body(&cartesia)["transcript"].as_str(), body(&cartesia)["speed"].as_f64()), (Some("One.\n\nTwo."), Some(1.25)));
        // A part that is no text is refused, on every hosted wire.
        let mixed = SlotRequest { messages: vec![Message { role: Role::User, parts: vec![text("One."), image("image/png", &[1])] }], ..voiced.clone() };
        for wire in [HostedWire::Cartesia, HostedWire::ElevenLabs, HostedWire::OpenAi] {
            assert_eq!(speech_request(wire, &mixed).unwrap_err().class, FailureClass::InvalidRequest, "{wire:?}");
        }
        // A typed voice and a raw `voice` param together; a param that names a fixed field.
        let twice = SlotRequest { params: [("voice".to_string(), "\"other\"".to_string())].into(), ..voiced.clone() };
        let fixed = SlotRequest { params: [("model_id".to_string(), "\"other\"".to_string())].into(), ..voiced.clone() };
        for wire in [HostedWire::Cartesia, HostedWire::ElevenLabs, HostedWire::OpenAi] {
            assert_eq!(speech_request(wire, &twice).unwrap_err().class, FailureClass::InvalidRequest, "{wire:?}");
        }
        assert_eq!(speech_request(HostedWire::Cartesia, &fixed).unwrap_err().class, FailureClass::InvalidRequest);
        // A raw voice id as the `voice` param speaks where no typed voice stands; these two wires have no default.
        let raw = request(CallKind::Speak, vec![text("One.")], &[("voice", "\"raw-voice-1\"")]);
        assert_eq!(speech_request(HostedWire::ElevenLabs, &raw).unwrap().path, "/v1/text-to-speech/raw-voice-1");
        let bare = request(CallKind::Speak, vec![text("One.")], &[]);
        assert_eq!(speech_request(HostedWire::ElevenLabs, &bare).unwrap_err().class, FailureClass::InvalidRequest);
        // The OpenAI protocol: `alloy` and MP3 when the call names neither; a format it does not name is refused.
        let openai = speech_request(HostedWire::OpenAi, &bare).unwrap();
        assert_eq!(openai.path, "/audio/speech");
        assert_eq!(body(&openai), json!({ "model": "stand-in-model", "input": "One.", "voice": "alloy", "response_format": "mp3" }));
        assert_eq!(body(&speech_request(HostedWire::OpenAi, &voiced).unwrap())["voice"], json!("stand-in-voice"));
        let odd = request(CallKind::Speak, vec![text("One.")], &[("response_format", "\"midi\"")]);
        assert_eq!(speech_request(HostedWire::OpenAi, &odd).unwrap_err().class, FailureClass::InvalidRequest);
        // Its answer is the encoded audio as it came, of the type the format names; no bytes is `empty`.
        let reply = |body: &'static [u8]| crate::forms::WireReply { status: 200, headers: &[], body };
        let Part::Audio { media_type, data } = parse_encoded_speech(&bare, reply(&[7, 8, 9])).unwrap() else { panic!("audio") };
        assert_eq!((media_type.as_str(), STANDARD.decode(data).unwrap()), ("audio/mpeg", vec![7, 8, 9]));
        assert_eq!(parse_encoded_speech(&bare, reply(&[])).unwrap_err().class, FailureClass::Empty);
    }

    fn holds(body: &[u8], needle: &[u8]) -> bool {
        body.windows(needle.len()).any(|window| window == needle)
    }

    #[test]
    fn an_image_call_with_references_is_an_edit_whose_form_holds_every_reference_in_order_fix_8614() {
        let plain = openai_image_request(&request(CallKind::Image, vec![text("a lighthouse")], &[])).unwrap();
        assert_eq!(plain.path, OPENAI_GENERATIONS_PATH, "no reference: the fields as JSON");
        let references: Vec<Part> = (0u8..5).map(|n| image(if n % 2 == 0 { "image/png" } else { "image/jpeg" }, &[0xF0, n, 0x0D, 0x0A, n])).collect();
        let mut parts = vec![text("a lighthouse")];
        parts.extend(references);
        let edit = openai_image_request(&request(CallKind::Image, parts, &[])).unwrap();
        assert_eq!(edit.path, OPENAI_EDITS_PATH);
        assert!(edit.headers.iter().any(|(name, value)| name == "content-type" && value.starts_with("multipart/form-data; boundary=")));
        let places: Vec<usize> = (0u8..5)
            .map(|n| {
                let name = format!("name=\"image[]\"; filename=\"reference-{n}.{}\"", if n % 2 == 0 { "png" } else { "jpg" });
                assert!(holds(&edit.body, &[0xF0, n, 0x0D, 0x0A, n]), "reference {n} goes whole, as bytes");
                edit.body.windows(name.len()).position(|window| window == name.as_bytes()).unwrap_or_else(|| panic!("reference {n} is a file of the form"))
            })
            .collect();
        assert!(places.windows(2).all(|pair| pair[0] < pair[1]), "in order, none dropped");
        assert!(holds(&edit.body, b"name=\"prompt\"\r\n\r\na lighthouse\r\n") && holds(&edit.body, b"name=\"model\"\r\n\r\nstand-in-model\r\n"));
        // A reference of a type the wire does not name, or one that is no base64, refuses the call before it is built.
        assert!(openai_image_request(&request(CallKind::Image, vec![text("x"), image("image/gif", b"gif")], &[])).is_err());
        let broken = Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: "not base64 !".into() } };
        assert!(openai_image_request(&request(CallKind::Image, vec![text("x"), broken], &[])).is_err());
    }

    #[test]
    fn a_mask_after_a_reference_makes_the_json_edit_and_a_mask_alone_or_twice_is_refused() {
        let mask = |media_type: &str| Part::ImageMask { media_type: media_type.into(), image: ImageContent::Base64 { data: STANDARD.encode([9u8, 9]) } };
        let edit = openai_image_request(&request(CallKind::Image, vec![text("a lighthouse"), image("image/png", &[1, 2, 3]), mask("image/png")], &[])).unwrap();
        assert_eq!(edit.path, OPENAI_EDITS_PATH);
        let body: serde_json::Value = serde_json::from_slice(&edit.body).expect("the masked edit is JSON");
        assert_eq!(body["images"], json!([{ "image_url": format!("data:image/png;base64,{}", STANDARD.encode([1u8, 2, 3])) }]));
        assert_eq!(body["mask"], json!({ "image_url": format!("data:image/png;base64,{}", STANDARD.encode([9u8, 9])) }));
        assert_eq!(body["prompt"], "a lighthouse");
        for refused in [
            vec![text("x"), mask("image/png")],
            vec![text("x"), image("image/png", &[1]), mask("image/png"), mask("image/png")],
            vec![text("x"), image("image/png", &[1]), mask("image/gif")],
        ] {
            assert_eq!(openai_image_request(&request(CallKind::Image, refused, &[])).unwrap_err().detail, "mask");
        }
    }

    #[test]
    fn a_transcription_is_a_form_of_one_audio_file_and_a_param_naming_a_fixed_field_is_refused_fix_8616() {
        let audio = Part::Audio { media_type: "audio/mpeg".into(), data: STANDARD.encode([7u8, 0, 13, 10, 7]) };
        let sent = transcription_request(&request(CallKind::Transcribe, vec![audio.clone()], &[("language", "\"en\"")])).unwrap();
        assert_eq!((sent.method.as_str(), sent.path.as_str()), ("POST", TRANSCRIPTIONS_PATH));
        assert!(holds(&sent.body, b"name=\"file\"; filename=\"audio.mp3\"\r\nContent-Type: audio/mpeg\r\n\r\n\x07\x00\r\n\x07\r\n"));
        assert!(holds(&sent.body, b"name=\"model\"\r\n\r\nstand-in-model\r\n") && holds(&sent.body, b"name=\"language\"\r\n\r\nen\r\n"));
        assert!(holds(&sent.body, b"name=\"response_format\"\r\n\r\njson\r\n"), "json when the call names none");
        for refused in [
            request(CallKind::Transcribe, vec![audio.clone()], &[("model", "\"another\"")]),
            request(CallKind::Transcribe, vec![audio.clone(), text("and words")], &[]),
            request(CallKind::Transcribe, vec![Part::Audio { media_type: "audio/wav".into(), data: String::new() }], &[]),
            request(CallKind::Speak, vec![audio.clone()], &[]),
        ] {
            assert_eq!(transcription_request(&refused).unwrap_err().class, FailureClass::InvalidRequest);
        }
    }

    #[test]
    fn a_transcription_answers_its_text_and_only_the_tokens_the_provider_counted() {
        let (parts, terminal) = transcription_answer(&json!({ "text": "the words heard", "usage": { "input_tokens": 9, "output_tokens": 4 } })).unwrap();
        assert_eq!(parts, vec![text("the words heard")]);
        assert_eq!(terminal.usage.map(|usage| (usage.input.total, usage.output.total)), Some((9, 4)));
        assert_eq!(transcription_answer(&json!({ "text": "w", "usage": { "seconds": 3 } })).unwrap().1.usage, None, "no token count is guessed");
        assert_eq!(transcription_answer(&json!({ "usage": {} })).unwrap_err().class, FailureClass::Empty);
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &crate::declarations(),
        "0.3.0 92c60cdb90753bb6fba3cb4c1991f9669d00681d24d4bedb53cb4f1c4ffa5256",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
