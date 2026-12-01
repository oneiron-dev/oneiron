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
fn the_hosted_speech_wire_alone_fills_the_cloner_and_its_delete_reaches_only_a_destructive_row() {
    for wire in Wire::ALL {
        let d = declaration(wire);
        assert_eq!(d.ports_filled.iter().any(|port| port.as_str() == "agentvoice.cloner"), wire == Wire::SpeechHosted);
    }
    let table = requests(Wire::SpeechHosted);
    assert!(table.shapes.iter().filter(|shape| shape.method == "DELETE").all(|shape| shape.class == RequestClass::Destructive));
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
        SlotRequest { kind: CallKind::Generate, model: "m".into(), route, messages: vec![Message { role: Role::User, parts }], tools, params: BTreeMap::new(), provider_options: BTreeMap::new(), schema: None, deadline: None }
    }

    fn wav(media_type: &str) -> Option<&'static str> {
        (media_type == "audio/wav").then_some("wav")
    }

    #[test]
    fn a_request_asks_each_capability_its_parts_need_and_not_stated_limits_admit_all() {
        let image = Part::Image { media_type: "image/png".into(), image: ImageContent::Url { url: "https://images.example.com/1.png".into() } };
        let tool = ToolSpec { name: "t".into(), description: String::new(), input_schema: "{}".into() };
        let asked = request(vec![image, Part::Audio { media_type: "audio/wav".into(), data: String::new() }], vec![tool]);
        assert_eq!(admit(&asked, &ModelLimits::not_stated(), &ResponseFormat::JsonObject, true, true, wav), Ok(()));
        let none = ModelLimits { streaming: false, tool_calling: false, tool_results: false, image_input: false, audio_input: false, json_response: false, reasoning: false, context_tokens: 0, max_output_tokens: 0 };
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
