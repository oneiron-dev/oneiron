//! Byte-for-byte positional postcard round-trip proofs for the real production model-window
//! routing and slot frames in `pack_model_routing::forms`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use pack_model_routing::forms::{
    AttemptAsked, Bind, CallAsked, CallKind, ImageContent, LoginHandle, Message, ModelLimits, Part,
    ReasoningKind, Role, Route, SlotRequest, SlotRequestOnRoute, ToolSpec,
};
use proptest::prelude::*;
use std::collections::BTreeMap;

fn sample_id(label: &str) -> Id {
    Id::of(
        Purpose::new("test.model_window_slot_frames"),
        &[label.as_bytes()],
    )
}

fn assert_slot_request_positional(request: &SlotRequest) {
    let encoded = postcard::to_allocvec(request).expect("SlotRequest encodes");
    let positional = postcard::to_allocvec(&(
        request.kind,
        &request.model,
        &request.route,
        &request.messages,
        &request.tools,
        &request.params,
        &request.provider_options,
        &request.schema,
        request.deadline,
        request.limits,
        &request.voice,
        &request.raw_controls,
    ))
    .expect("positional SlotRequest tuple encodes");
    assert_eq!(encoded, positional);
    let decoded: SlotRequest = postcard::from_bytes(&encoded).expect("SlotRequest decodes");
    assert_eq!(decoded, *request);
}

fn assert_slot_request_on_route_positional(on_route: &SlotRequestOnRoute) {
    let encoded = postcard::to_allocvec(on_route).expect("SlotRequestOnRoute encodes");
    let request_bytes = postcard::to_allocvec(&on_route.request).expect("SlotRequest encodes");
    let route_name_bytes = postcard::to_allocvec(&on_route.route_name).expect("route_name encodes");
    let mut concatenated = Vec::with_capacity(request_bytes.len() + route_name_bytes.len());
    concatenated.extend_from_slice(&request_bytes);
    concatenated.extend_from_slice(&route_name_bytes);
    assert_eq!(encoded, concatenated);

    let positional = postcard::to_allocvec(&(&on_route.request, &on_route.route_name))
        .expect("positional SlotRequestOnRoute tuple encodes");
    assert_eq!(encoded, positional);

    let decoded: SlotRequestOnRoute =
        postcard::from_bytes(&encoded).expect("SlotRequestOnRoute decodes");
    assert_eq!(decoded, *on_route);

    let prefix: SlotRequest = postcard::from_bytes(&encoded)
        .expect("SlotRequest decodes as prefix of SlotRequestOnRoute");
    assert_eq!(prefix, on_route.request);
}

fn assert_call_asked_positional(call: &CallAsked) {
    let encoded = postcard::to_allocvec(call).expect("CallAsked encodes");
    let positional = postcard::to_allocvec(&(
        &call.bind,
        &call.messages,
        &call.tools,
        &call.params,
        &call.schema,
        call.deadline,
        call.nobody_waits,
        &call.voice,
    ))
    .expect("positional CallAsked tuple encodes");
    assert_eq!(encoded, positional);
    let decoded: CallAsked = postcard::from_bytes(&encoded).expect("CallAsked decodes");
    assert_eq!(decoded, *call);
}

fn assert_attempt_asked_positional(attempt: &AttemptAsked) {
    let encoded = postcard::to_allocvec(attempt).expect("AttemptAsked encodes");
    let positional = postcard::to_allocvec(&(
        &attempt.offer,
        attempt.kind,
        &attempt.call,
        attempt.ends_when_held,
    ))
    .expect("positional AttemptAsked tuple encodes");
    assert_eq!(encoded, positional);
    let decoded: AttemptAsked = postcard::from_bytes(&encoded).expect("AttemptAsked decodes");
    assert_eq!(decoded, *attempt);
}

fn rich_messages() -> Vec<Message> {
    vec![
        Message {
            role: Role::System,
            parts: vec![Part::Text {
                text: "follow instructions".to_string(),
                signature: None,
            }],
        },
        Message {
            role: Role::User,
            parts: vec![
                Part::Text {
                    text: "summarize attachment".to_string(),
                    signature: Some("sig-1".to_string()),
                },
                Part::Image {
                    media_type: "image/png".to_string(),
                    image: ImageContent::Base64 {
                        data: "AAAA".to_string(),
                    },
                },
                Part::ImageMask {
                    media_type: "image/png".to_string(),
                    image: ImageContent::Url {
                        url: "https://files.example.invalid/mask.png".to_string(),
                    },
                },
                Part::Audio {
                    media_type: "audio/wav".to_string(),
                    data: "BBBB".to_string(),
                },
            ],
        },
        Message {
            role: Role::Assistant,
            parts: vec![
                Part::Reasoning {
                    text: "checking details".to_string(),
                    signature: Some("rsig-1".to_string()),
                    kind: ReasoningKind::Summary,
                    data: Some("opaque".to_string()),
                },
                Part::ToolCall {
                    call_id: "call-1".to_string(),
                    name: "lookup".to_string(),
                    input: "{\"q\":\"status\"}".to_string(),
                    signature: None,
                },
            ],
        },
        Message {
            role: Role::Tool,
            parts: vec![
                Part::ToolResult {
                    call_id: "call-1".to_string(),
                    output: "{\"ok\":true}".to_string(),
                    is_error: false,
                },
                Part::Vector {
                    values: vec![0.25, -0.5, 1.0],
                },
                Part::Score {
                    index: 0,
                    score: 0.75,
                },
            ],
        },
    ]
}

fn rich_tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "lookup".to_string(),
        description: "Look up one item".to_string(),
        input_schema: "{\"type\":\"object\"}".to_string(),
    }]
}

#[test]
fn slot_request_and_on_route_round_trip_byte_for_byte() {
    let rich_request = SlotRequest {
        kind: CallKind::Generate,
        model: "sample-model-v1".to_string(),
        route: Route {
            provider: "sample-provider".to_string(),
            codec: "openai.responses".to_string(),
            host: Some("models.example.invalid".to_string()),
            base_path: "/v1".to_string(),
            login: Some(LoginHandle {
                login: sample_id("login.primary"),
                account: sample_id("account.primary"),
            }),
        },
        messages: rich_messages(),
        tools: rich_tools(),
        params: BTreeMap::from([
            ("max_output_tokens".to_string(), "1024".to_string()),
            ("temperature".to_string(), "0.25".to_string()),
        ]),
        provider_options: BTreeMap::from([(
            "sample-provider".to_string(),
            "{\"k\":1}".to_string(),
        )]),
        schema: Some(
            "{\"type\":\"object\",\"properties\":{\"ok\":{\"type\":\"boolean\"}}}".to_string(),
        ),
        deadline: Some(Moment(1_700_000_050_000)),
        limits: ModelLimits {
            streaming: true,
            tool_calling: true,
            tool_results: true,
            image_input: true,
            audio_input: true,
            json_response: true,
            reasoning: true,
            context_tokens: 128_000,
            max_output_tokens: 8_192,
            prefill: true,
            reasoning_history: true,
            provider_max_output_tokens: 4_096,
        },
        voice: Some("calm".to_string()),
        raw_controls: vec!["tools".to_string(), "json_schema".to_string()],
    };
    assert_slot_request_positional(&rich_request);
    assert_slot_request_on_route_positional(&SlotRequestOnRoute {
        request: rich_request,
        route_name: "model.route.sample-provider".to_string(),
    });

    let minimal_request = SlotRequest {
        kind: CallKind::Embed,
        model: "sample-embed".to_string(),
        route: Route {
            provider: "local-provider".to_string(),
            codec: "local".to_string(),
            host: None,
            base_path: String::new(),
            login: None,
        },
        messages: Vec::new(),
        tools: Vec::new(),
        params: BTreeMap::new(),
        provider_options: BTreeMap::new(),
        schema: None,
        deadline: None,
        limits: ModelLimits::default(),
        voice: None,
        raw_controls: Vec::new(),
    };
    assert_slot_request_positional(&minimal_request);
    assert_slot_request_on_route_positional(&SlotRequestOnRoute {
        request: minimal_request,
        route_name: "model.route.local-provider".to_string(),
    });
}

#[test]
fn call_asked_and_attempt_asked_round_trip_byte_for_byte() {
    let rich_call = CallAsked {
        bind: Bind::Role("chat".to_string()),
        messages: rich_messages(),
        tools: rich_tools(),
        params: BTreeMap::from([("temperature".to_string(), "0.5".to_string())]),
        schema: Some("{\"type\":\"object\"}".to_string()),
        deadline: Some(Moment(1_700_000_090_000)),
        nobody_waits: true,
        voice: Some("sample-provider/calm".to_string()),
    };
    assert_call_asked_positional(&rich_call);
    assert_attempt_asked_positional(&AttemptAsked {
        offer: "offer.sample.primary".to_string(),
        kind: CallKind::Generate,
        call: rich_call,
        ends_when_held: true,
    });

    let minimal_call = CallAsked {
        bind: Bind::Purpose("extract".to_string()),
        messages: Vec::new(),
        tools: Vec::new(),
        params: BTreeMap::new(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    };
    assert_call_asked_positional(&minimal_call);
    assert_attempt_asked_positional(&AttemptAsked {
        offer: "offer.sample.secondary".to_string(),
        kind: CallKind::Speak,
        call: minimal_call,
        ends_when_held: false,
    });
}

fn arb_call_kind() -> impl Strategy<Value = CallKind> {
    prop_oneof![
        Just(CallKind::Generate),
        Just(CallKind::Embed),
        Just(CallKind::Rerank),
        Just(CallKind::Tag),
        Just(CallKind::Score),
        Just(CallKind::Transcribe),
        Just(CallKind::Speak),
        Just(CallKind::Image),
    ]
}

proptest! {
    #[test]
    fn production_slot_frames_match_positional_tuples_for_generated_inputs(
        kind in arb_call_kind(),
        use_role in any::<bool>(),
        model in "[a-z0-9._-]{1,24}",
        route_name in "model\\.route\\.[a-z0-9-]{1,16}",
        prompt in "[a-z0-9 ]{0,32}",
        schema in proptest::option::of("\\{\"type\":\"[a-z]{3,8}\"\\}"),
        deadline in proptest::option::of(any::<u64>()),
        voice in proptest::option::of("[a-z0-9/-]{1,16}"),
        nobody_waits in any::<bool>(),
        ends_when_held in any::<bool>(),
        context_tokens in any::<u64>(),
    ) {
        let messages = vec![Message {
            role: Role::User,
            parts: vec![Part::Text { text: prompt, signature: None }],
        }];
        let request = SlotRequest {
            kind,
            model: model.clone(),
            route: Route {
                provider: "sample-provider".to_string(),
                codec: "openai.chat".to_string(),
                host: Some("models.example.invalid".to_string()),
                base_path: "/v1".to_string(),
                login: Some(LoginHandle {
                    login: sample_id("prop.login"),
                    account: sample_id("prop.account"),
                }),
            },
            messages: messages.clone(),
            tools: Vec::new(),
            params: BTreeMap::from([("temperature".to_string(), "0.1".to_string())]),
            provider_options: BTreeMap::new(),
            schema: schema.clone(),
            deadline: deadline.map(Moment),
            limits: ModelLimits {
                tool_calling: true,
                context_tokens,
                ..ModelLimits::default()
            },
            voice: voice.clone(),
            raw_controls: vec!["tools".to_string()],
        };
        assert_slot_request_positional(&request);
        assert_slot_request_on_route_positional(&SlotRequestOnRoute {
            request,
            route_name,
        });

        let bind = if use_role {
            Bind::Role("chat".to_string())
        } else {
            Bind::Purpose("extract".to_string())
        };
        let call = CallAsked {
            bind,
            messages,
            tools: Vec::new(),
            params: BTreeMap::new(),
            schema,
            deadline: deadline.map(Moment),
            nobody_waits,
            voice,
        };
        assert_call_asked_positional(&call);
        assert_attempt_asked_positional(&AttemptAsked {
            offer: format!("offer.{model}"),
            kind,
            call,
            ends_when_held,
        });
    }
}
