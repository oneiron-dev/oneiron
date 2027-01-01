//! The declarations and the pure parts, on their own.

use crate::forms::{CallKind, DETAIL_MAX_BYTES, Failure, FailureClass, RESETS_MAX, SpentKind};
use crate::{Wire, bounded, call_kinds, codecs, declaration, declarations, requests};
use core_pack_api::decls::secret::RequestClass;
use proptest::prelude::*;

pub(crate) fn codec_request(
    kind: CallKind,
    model: &str,
    provider: &str,
    codec: &str,
    messages: Vec<crate::forms::Message>,
) -> crate::forms::SlotRequest {
    let mut request = crate::test_slot::request(kind, model, provider, codec);
    request.route.base_path = "/v1".into();
    request.limits = crate::forms::limits_not_stated();
    request.messages = messages;
    request
}

#[test]
fn each_codec_names_one_wire_and_its_declared_operations_match_its_requests() {
    use core_pack_api::decls::setting::{PlaceKind, SetBy, Value};
    let mut seen = std::collections::BTreeSet::new();
    assert_eq!(declarations().len(), Wire::ALL.len());
    for wire in Wire::ALL {
        let d = declaration(wire);
        assert_eq!(Wire::of_pack(&d.name), Some(wire));
        assert!(d.verbs.iter().all(|v| v.name.is_under(&d.name)));
        assert!(d.keys.iter().all(|k| k.name.is_under(&d.name)));
        assert!(!call_kinds(wire).is_empty() && !codecs(wire).is_empty());
        for codec in codecs(wire) {
            assert!(seen.insert(*codec), "{codec}");
        }
        let table = requests(wire);
        for (class, op) in [
            (RequestClass::Read, "provider.read"),
            (RequestClass::Send, "provider.send"),
            (RequestClass::Destructive, "provider.delete"),
        ] {
            let declared = d.ports_offered.iter().any(|p| p.operation(&wire.name(op)).is_some());
            assert_eq!(declared, table.shapes.iter().any(|s| s.class == class), "{wire:?} {op}");
        }
        assert!(table.shapes.iter().all(|s| s.class != RequestClass::Pay));
        if !crate::awaits_answer(wire) {
            continue;
        }
        let port = d.ports_offered.iter().find(|p| p.name == wire.provider_port()).unwrap();
        let verb = |name| d.verbs.iter().find(|v| v.name == name).unwrap();
        let awaited = |name: &str| {
            let op = wire.name(name);
            assert!(verb(wire.serve()).ports.iter().any(|call| call.operation == op));
            assert!(port.operation(&op).unwrap().is_awaited_send(), "{wire:?}");
        };
        awaited("provider.send");
        if wire == Wire::Embed {
            awaited("provider.named_send");
            let key = d.keys.iter().find(|k| k.name.as_str() == "wire_embed.servers").unwrap();
            assert_eq!(key.set_by, SetBy::Risky);
            assert_eq!(key.places, [PlaceKind::Vault]);
            assert_eq!(key.default, Value::Map(Default::default()));
            for path in ["/embeddings", "/embed"] {
                assert!(d.requests.shapes.iter().any(|row| row.setting_naming_the_host() == Some(key.name.as_str())
                    && row.method == "POST"
                    && row.path == path
                    && row.class == RequestClass::Send));
            }
        }
        if wire.fills_cloner() {
            for last in ["clone_make", "clone_delete"] {
                let entry = verb(wire.name(last));
                assert_eq!(entry.on_outcome, Some(wire.clone_end_entry(last)));
                assert!(!port.operation(&entry.ports[0].operation).unwrap().is_awaited_send());
            }
        }
    }
    assert!(call_kinds(Wire::Chat).contains(&CallKind::Generate));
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
    assert!(
        table
            .shapes
            .iter()
            .filter(|shape| shape.class == RequestClass::Destructive)
            .all(|shape| shape.method == "DELETE"),
        "no other row is destructive"
    );
    // The delete entry reaches the provider through the delete operation and no other; make and look do not reach it.
    let d = declaration(Wire::SpeechHosted);
    let delete_operation = Wire::SpeechHosted.name("provider.delete");
    for verb in &d.verbs {
        let reaches_delete = verb.ports.iter().any(|call| call.operation == delete_operation);
        assert_eq!(reaches_delete, verb.name == Wire::SpeechHosted.name("clone_delete"), "{}", verb.name);
    }
    let delete =
        d.verbs.iter().find(|verb| verb.name == Wire::SpeechHosted.name("clone_delete")).expect("the delete entry");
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
fn a_providers_finish_reason_with_an_authored_prefix_is_stored_behind_provider_by_every_codec() {
    use crate::forms::Finish;
    use serde_json::json;
    let other = |name: &str| Finish::Other { name: name.to_string() };
    let chat = |reason: &str| crate::chat::parse_response(&json!({ "choices": [{ "index": 0, "message": { "role": "assistant", "content": "hi" }, "finish_reason": reason }] }), 0).expect("decodes").1.finish;
    let messages = |reason: &str| crate::messages::parse_response(&json!({ "content": [{ "type": "text", "text": "hi" }], "stop_reason": reason })).expect("decodes").1.finish;
    let gemini = |reason: &str| crate::gemini::parse_response(json!({ "candidates": [{ "content": { "parts": [{ "text": "hi" }] }, "finishReason": reason }] })).expect("decodes").1.finish;
    let responses = |status: &str| {
        let body = json!({"status":status, "output":[{"type":"message", "content":[{"text":"hi"}]}]});
        crate::responses::parse_output(&body).unwrap().1.finish
    };
    for (name, finish) in [
        ("chat", &chat as &dyn Fn(&str) -> Finish),
        ("messages", &messages),
        ("gemini", &gemini),
        ("responses", &responses),
    ] {
        assert_eq!(finish("authored:x"), other("provider:authored:x"), "{name}");
        assert_eq!(finish("fallback:y"), other("provider:fallback:y"), "{name}");
        assert_eq!(finish("pause_turn"), other("pause_turn"), "{name}");
    }
}

/// The order of the closed list is the names file's: postcard numbers the variants from 0 in that order.
#[test]
fn the_failure_classes_encode_in_the_order_of_the_names_file() {
    for (number, class) in FailureClass::ALL.into_iter().enumerate() {
        assert_eq!(postcard::to_allocvec(&class).expect("plain data"), vec![number as u8]);
    }
}

proptest! {
    /// A failure as the port carries it: a detail of at most 200 bytes that is a prefix of the provider's, cut at a
    /// character's edge; at most 8 reset moments, the earliest, in order; a spent kind only on a spent quota.
    #[test]
    fn a_failure_is_bounded_as_the_port_carries_it(detail in "\\PC{0,300}", resets in proptest::collection::vec(any::<u64>(), 0..20), class in 0usize..14) {
        let class = FailureClass::ALL[class];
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

#[test]
fn an_image_must_be_complete_and_a_filter_refusal_is_distinct_from_an_empty_answer() {
    use crate::media::{gemini_image_answer, openai_image_answer};
    use serde_json::json;
    let filtered = json!({"candidates":[{"finishReason":"IMAGE_SAFETY","content":{"parts":[{"text":"no"}]}}]});
    for reply in [filtered, json!({"promptFeedback":{"blockReason":"OTHER"}})] {
        assert_eq!(gemini_image_answer(&reply).unwrap_err().class, FailureClass::ContentFiltered);
    }
    assert_eq!(gemini_image_answer(&json!({"candidates":[]})).unwrap_err().class, FailureClass::Empty);
    for body in [
        json!({"data":[]}),
        json!({"data":[{"b64_json":"cG5n"},{"b64_json":"cG5n"}]}),
        json!({"data":[{"url":"https://images.example.com/1.png"}]}),
        json!({"data":[{"b64_json":""}]}),
        json!({"data":[{"b64_json":"not base64!"}]}),
        json!([]),
    ] {
        assert_eq!(openai_image_answer(body, &Default::default()).unwrap_err().class, FailureClass::Empty);
    }
}

mod capabilities {
    use crate::forms::{CallKind, ModelLimits, Role, SlotRequest, WireRequest, limits_not_stated};
    use crate::test_slot::{message, request};
    use proptest::prelude::*;
    use serde_json::{Map, Value, json};

    const KEYS: [&str; 4] = ["max_tokens", "max_completion_tokens", "max_output_tokens", "maxOutputTokens"];

    fn input(provider: u64, model: u64) -> SlotRequest {
        let mut r = request(CallKind::Generate, "m", "p", "openai.chat");
        r.route.base_path = "/v1".into();
        r.messages.push(message(Role::User, "hi"));
        r.limits =
            ModelLimits { provider_max_output_tokens: provider, max_output_tokens: model, ..limits_not_stated() };
        r
    }

    fn payloads(r: &SlotRequest) -> [Value; 3] {
        use crate::{chat, messages, responses};
        let body = |built: WireRequest| serde_json::from_slice(&built.body).unwrap();
        let limits = &r.limits;
        let turn = responses::build_turn(r, limits, &Default::default(), false, false).unwrap();
        [
            body(chat::build_request(r, limits, false).unwrap()),
            body(messages::build_request(r, limits, 9000, false).unwrap()),
            body(turn.request),
        ]
    }

    fn check(r: &SlotRequest, want: u64) {
        for (body, key) in payloads(r).into_iter().zip(["max_tokens", "max_tokens", "max_output_tokens"]) {
            assert_eq!(body[key], want, "{body}");
            for other in &KEYS[..3] {
                if *other != key {
                    assert!(body.get(*other).is_none(), "{body}");
                }
            }
            if r.params.contains_key("temperature") {
                assert_eq!(body["temperature"], json!(0.2));
            }
        }
    }

    #[test]
    fn raw_provider_options_cannot_lift_a_stricter_cap_or_leave_an_alias() {
        let mut r = input(0, u64::MAX);
        r.params.insert("max_output_tokens".into(), "100".into());
        r.provider_options
            .insert("openai".into(), json!({"max_tokens":99999,"max_completion_tokens":50000}).to_string());
        r.provider_options.insert("anthropic".into(), json!({"max_tokens":99999}).to_string());
        check(&r, 100);
        for &key in &KEYS[..3] {
            for (caller, raw, provider, model, want) in [
                (200, Some(4000), 0, u64::MAX, 200),
                (200, Some(4000), 8000, 16000, 200),
                (4000, Some(200), 0, u64::MAX, 200),
                (4000, Some(200), 8000, 16000, 200),
                (200, Some(4000), 150, 1000, 150),
                (4000, Some(200), 1000, 150, 150),
                (200, None, 0, u64::MAX, 200),
            ] {
                let mut r = input(provider, model);
                r.params.insert(key.into(), caller.to_string());
                r.params.insert("temperature".into(), "0.8".into());
                let opts = json!({key:raw,"temperature":0.2}).to_string();
                for provider in ["openai", "anthropic"] {
                    r.provider_options.insert(provider.into(), opts.clone());
                }
                check(&r, want);
            }
        }
    }

    #[test]
    fn a_provider_cap_is_sent_even_without_a_caller_limit() {
        for (asked, model, want) in
            [(None, u64::MAX, 4096), (Some(9000), u64::MAX, 4096), (Some(100), u64::MAX, 100), (None, 2000, 2000)]
        {
            let mut r = input(4096, model);
            if let Some(n) = asked {
                r.params.insert("max_output_tokens".into(), n.to_string());
            }
            check(&r, want);
            let gemini = crate::gemini::build_request(&r, &r.limits, false).unwrap();
            let body: Value = serde_json::from_slice(&gemini.body).unwrap();
            assert_eq!(body["generationConfig"]["maxOutputTokens"], want);
        }
        assert_eq!(payloads(&input(0, 2000))[0]["max_tokens"], Value::Null);
    }

    fn caps() -> impl Strategy<Value = [Option<Option<u64>>; 4]> {
        proptest::array::uniform4(proptest::option::of(proptest::option::of(0u64..100_000)))
    }

    proptest! {
        #[test]
        fn output_cap_with_options_folds_tightest_limit(
            caller in caps(), raw in caps(), provider in proptest::option::of(1u64..100_000),
            model in proptest::option::of(1u64..100_000), fallback in proptest::option::of(0u64..100_000),
            field in 0usize..4,
        ) {
            let values = |caps: [Option<Option<u64>>;4], temperature| {
                let mut result = Map::from_iter([("temperature".into(),json!(temperature))]);
                for (key,cap) in KEYS.into_iter().zip(caps) {
                    if let Some(value) = cap { result.insert(key.into(),json!(value)); }
                }
                result
            };
            let mut body = values(caller,0.8);
            let limits = input(provider.unwrap_or(0),model.unwrap_or(u64::MAX)).limits;
            crate::wire_common::apply_output_cap_with_options(
                &mut body,values(raw,0.2),KEYS[field],&limits,fallback,
            );
            let end = if field == 3 { 4 } else { 3 };
            let requested = caller[..end].iter().chain(&raw[..end]).copied().flatten().flatten().min();
            let mut expected = Map::from_iter([("temperature".into(),json!(0.2))]);
            if let Some(limit) = requested.or(provider).or(fallback) {
                let cap = [Some(limit),provider,model].into_iter().flatten().min().unwrap();
                expected.insert(KEYS[field].into(),json!(cap));
            }
            if field != 3 && let Some(extra) = raw[3].or(caller[3]) {
                expected.insert(KEYS[3].into(),json!(extra));
            }
            prop_assert_eq!(body,expected);
        }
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
    use crate::forms::{CallKind, FailureClass, ImageContent, Message, Part, Role, SlotRequest};
    use crate::media::{
        OPENAI_EDITS_PATH, OPENAI_GENERATIONS_PATH, TRANSCRIPTIONS_PATH, openai_image_request, transcription_answer,
        transcription_request,
    };
    use crate::test_slot::text;
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde_json::json;

    fn request(kind: CallKind, parts: Vec<Part>, params: &[(&str, &str)]) -> SlotRequest {
        let messages = vec![Message { role: Role::User, parts }];
        let mut r = super::codec_request(kind, "stand-in-model", "p", "c", messages);
        r.params = params.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        r
    }

    fn image(media_type: &str, bytes: &[u8]) -> Part {
        Part::Image { media_type: media_type.into(), image: ImageContent::Base64 { data: STANDARD.encode(bytes) } }
    }

    #[test]
    fn a_speak_call_is_text_only_joined_by_blank_lines_in_one_voice_with_its_params_beside_the_fixed_fields() {
        use crate::speech_hosted::{HostedWire, parse_encoded_speech, speech_request};
        let body =
            |request: &crate::forms::WireRequest| serde_json::from_slice::<serde_json::Value>(&request.body).unwrap();
        let mut voiced = request(CallKind::Speak, vec![text("One."), text("Two.")], &[("speed", "1.25")]);
        voiced.voice = Some("stand-in-voice".into());
        let cartesia = speech_request(HostedWire::Cartesia, &voiced).unwrap();
        assert_eq!(
            (body(&cartesia)["transcript"].as_str(), body(&cartesia)["speed"].as_f64()),
            (Some("One.\n\nTwo."), Some(1.25))
        );
        let mixed = SlotRequest {
            messages: vec![Message { role: Role::User, parts: vec![text("One."), image("image/png", &[1])] }],
            ..voiced.clone()
        };
        let twice = SlotRequest { params: [("voice".to_string(), "\"other\"".to_string())].into(), ..voiced.clone() };
        let fixed =
            SlotRequest { params: [("model_id".to_string(), "\"other\"".to_string())].into(), ..voiced.clone() };
        for wire in [HostedWire::Cartesia, HostedWire::ElevenLabs, HostedWire::OpenAi] {
            for invalid in [&mixed, &twice] {
                assert_eq!(speech_request(wire, invalid).unwrap_err().class, FailureClass::InvalidRequest, "{wire:?}");
            }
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
        assert_eq!(
            body(&openai),
            json!({ "model": "stand-in-model", "input": "One.", "voice": "alloy", "response_format": "mp3" })
        );
        assert_eq!(body(&speech_request(HostedWire::OpenAi, &voiced).unwrap())["voice"], json!("stand-in-voice"));
        let odd = request(CallKind::Speak, vec![text("One.")], &[("response_format", "\"midi\"")]);
        assert_eq!(speech_request(HostedWire::OpenAi, &odd).unwrap_err().class, FailureClass::InvalidRequest);
        // Its answer is the encoded audio as it came, of the type the format names; no bytes is `empty`.
        let reply = |body: &'static [u8]| crate::forms::WireReply { status: 200, headers: &[], body };
        let Part::Audio { media_type, data } = parse_encoded_speech(&bare, reply(&[7, 8, 9])).unwrap() else {
            panic!("audio")
        };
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
        "0.6.0 6f97b71ba3462dff049029835b0b1cbdb14d5dbf89160d4c74b2137392e4d924",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
