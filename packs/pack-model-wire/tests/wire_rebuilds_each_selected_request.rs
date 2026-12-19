//! Integration and property tests for `pack-model-wire`'s pinned `WindowCodec`,
//! `WireBody::window_request`, and `WireBody::matches_window_request`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::secret::Destination;
use core_pack_api::decls::setting::Value;
use core_pack_api::leave::{Group, Input, Plan, Reason, Report, Selection};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, FarAnswer, InnerCall, LoginUse,
    LookUpFrame, PortAnswer, PortCall, RequestFrame, RequestKey, SettingsInForce,
};
use pack_model_wire::forms::{
    CallKind, Clip, CloneDelete, CloneDeleted, CloneLook, CloneMade, CloneMake, CloneSeen,
    FailureClass, ImageContent, LoginHandle, Message, ModelLimits, Part, Role, Route, SlotAnswer,
    SlotRequest, TargetState, ToolSpec, names as form_names,
};
use pack_model_wire::{Wire, body, keys, speech_hosted};
use proptest::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;

type WindowDispatch = (PortCall, Vec<u8>, Range<usize>, Vec<usize>);

fn synth_id(label: &str) -> Id {
    Id::of(Purpose::new("wire.window.test"), &[label.as_bytes()])
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("encode postcard")
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("decode postcard")
}

fn act_cx(at: u64, settings: &[(Name, Value)]) -> ActContext {
    let holder = Holder {
        kind: HolderKind::Person,
        id: synth_id("person.alpha"),
    };
    let settings: SettingsInForce = settings
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    ActContext {
        actor: holder,
        for_whom: holder,
        place: Place::whole_world(synth_id("world.alpha")),
        settings,
        at: Moment(at),
        act: synth_id("act.alpha"),
        scope: ScopeValue::nothing(holder.id, Moment(at)),
    }
}

fn login_handle() -> LoginHandle {
    LoginHandle {
        login: synth_id("login.alpha"),
        account: synth_id("account.alpha"),
    }
}

fn far_json(status: u16, body: serde_json::Value) -> FarAnswer {
    FarAnswer {
        status,
        body: serde_json::to_vec(&body).expect("json"),
        ..FarAnswer::default()
    }
}

fn far_bytes(status: u16, body: Vec<u8>) -> FarAnswer {
    FarAnswer {
        status,
        body,
        ..FarAnswer::default()
    }
}

fn text_part(text: &str) -> Part {
    Part::Text {
        text: text.into(),
        signature: None,
    }
}

fn user_text(text: &str) -> Message {
    Message {
        role: Role::User,
        parts: vec![text_part(text)],
    }
}

fn image_part() -> Part {
    Part::Image {
        media_type: "image/png".into(),
        image: ImageContent::Base64 {
            data: "AQID".into(),
        },
    }
}

fn audio_part() -> Part {
    Part::Audio {
        media_type: "audio/wav".into(),
        data: "UklGRg==".into(),
    }
}

fn base_slot(
    kind: CallKind,
    model: &str,
    codec: &str,
    host: Option<&str>,
    base_path: &str,
    login: Option<LoginHandle>,
    deadline: Option<Moment>,
) -> SlotRequest {
    SlotRequest {
        kind,
        model: model.into(),
        route: Route {
            provider: "stand-in-provider".into(),
            codec: codec.into(),
            host: host.map(str::to_owned),
            base_path: base_path.into(),
            login,
        },
        messages: Vec::new(),
        tools: Vec::new(),
        params: BTreeMap::new(),
        provider_options: BTreeMap::new(),
        schema: None,
        deadline,
        limits: ModelLimits::not_stated(),
        voice: None,
        raw_controls: Vec::new(),
    }
}

fn slot_plan(
    wire: Wire,
    base: &SlotRequest,
    runs: &[Vec<Message>],
    rerank_deps: bool,
) -> (Plan, Vec<(Input, Vec<u8>)>, Vec<u8>) {
    let mut groups = Vec::with_capacity(runs.len());
    let mut values = Vec::with_capacity(runs.len());
    let mut full = base.clone();
    for (idx, run) in runs.iter().enumerate() {
        let ordinal = u32::try_from(idx).expect("ordinal");
        let dependencies = if rerank_deps && idx > 0 {
            vec![Input::Ingress(0)]
        } else {
            Vec::new()
        };
        groups.push(Group {
            part: form_names::SLOT_REQUEST,
            occurrence: ordinal,
            root: Input::Ingress(ordinal),
            dependencies,
        });
        let mut fragment = base.clone();
        fragment.messages = run.clone();
        values.push((Input::Ingress(ordinal), encode(&fragment)));
        full.messages.extend(run.iter().cloned());
    }
    let plan = Plan {
        recipe: wire.serve(),
        groups,
        marks: Vec::new(),
        work: Vec::new(),
    };
    (plan, values, encode(&full))
}

fn atomic_plan<T: Serialize>(
    recipe: Name,
    part: Name,
    value: &T,
) -> (Plan, Vec<(Input, Vec<u8>)>, Vec<u8>) {
    let bytes = encode(value);
    let plan = Plan {
        recipe,
        groups: vec![Group {
            part,
            occurrence: 0,
            root: Input::Ingress(0),
            dependencies: Vec::new(),
        }],
        marks: Vec::new(),
        work: Vec::new(),
    };
    (plan, vec![(Input::Ingress(0), bytes.clone())], bytes)
}

fn select<'p>(plan: &'p Plan, rejected: &[(usize, Reason)]) -> Selection<'p> {
    Report::default()
        .record(plan, rejected)
        .expect("record selection")
}

struct EmptyView;

impl View for EmptyView {
    fn get(&self, _: &RowKey) -> Option<Row> {
        None
    }
    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        0
    }
}

struct RecordingCore {
    answers: RefCell<VecDeque<PortAnswer>>,
    calls: RefCell<Vec<(PortCall, Vec<u8>, bool)>>,
}

impl RecordingCore {
    fn with_answers(answers: Vec<PortAnswer>) -> Self {
        Self {
            answers: RefCell::new(answers.into()),
            calls: RefCell::new(Vec::new()),
        }
    }
}

impl CoreCalls for RecordingCore {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(
            Name::new("wire.window.test.no_verb"),
            format!("no verb {verb}"),
        ))
    }

    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        self.calls
            .borrow_mut()
            .push((call.clone(), request.to_vec(), bound.is_some()));
        self.answers
            .borrow_mut()
            .pop_front()
            .expect("scripted port answer")
    }

    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }

    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(
            Name::new("wire.window.test.no_blob"),
            "no blob",
        ))
    }

    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(
            Name::new("wire.window.test.no_blob"),
            "no blob",
        ))
    }

    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }
}

fn call_entry(
    wire: Wire,
    entry: &Name,
    cx: &ActContext,
    args: Vec<u8>,
    core: &RecordingCore,
) -> Result<core_pack_api::Answer, Refusal> {
    let input = ActInput {
        args,
        ..ActInput::default()
    };
    body(wire).call(entry, cx, &EmptyView, &encode(&input), core)
}

fn run_and_verify_dispatches(
    wire: Wire,
    cx: &ActContext,
    selection: &Selection<'_>,
    values: &[(Input, Vec<u8>)],
    scripted_fars: &[FarAnswer],
) -> (core_pack_api::Answer, Vec<WindowDispatch>) {
    let wb = body(wire);
    let codec = wb.window_codec().expect("fixed wire has window_codec");
    let projected = codec
        .project(selection, values)
        .expect("project selected args");
    let core = RecordingCore::with_answers(
        scripted_fars
            .iter()
            .map(|far| PortAnswer::Answered(far.encode()))
            .collect(),
    );
    let answer = call_entry(wire, &selection.plan().recipe, cx, projected, &core)
        .expect("wire entry answers");
    let recorded = core.calls.borrow().clone();
    assert_eq!(recorded.len(), scripted_fars.len(), "{wire:?}: call count");

    let mut verified = Vec::with_capacity(recorded.len());
    for (idx, (call, frame_bytes, had_bound)) in recorded.into_iter().enumerate() {
        assert!(!had_bound, "{wire:?}: outside port takes no bound envelope");
        let prior = &scripted_fars[..idx];
        let expected = wb
            .window_request(cx, selection, values, prior)
            .expect("expected next legal dispatch");
        let actual = (call, frame_bytes, expected.2.clone(), expected.3.clone());
        assert!(
            wb.matches_window_request(cx, selection, values, prior, &actual),
            "{wire:?} step {idx}: matches_window_request must hold"
        );
        assert_eq!(
            actual, expected,
            "{wire:?} step {idx}: exact dispatch match"
        );
        verified.push(actual);
    }
    assert!(
        wb.window_request(cx, selection, values, scripted_fars)
            .is_none(),
        "{wire:?}: exhausted or stopped attempt must yield None"
    );
    (answer, verified)
}

fn verify_single_request_wires() {
    let deadline = Some(Moment(500));
    let cx = act_cx(100, &[(keys::MESSAGES_MAX_OUTPUT_TOKENS, Value::Int(1234))]);

    // Chat (with joint tool pair and reversed values slice order)
    {
        let mut base = base_slot(
            CallKind::Generate,
            "stand-in-chat",
            "openai.chat",
            Some("api.openai.com"),
            "/v1/",
            Some(login_handle()),
            deadline,
        );
        base.tools.push(ToolSpec {
            name: "lookup".into(),
            description: "look up a value".into(),
            input_schema: r#"{"type":"object"}"#.into(),
        });
        let runs = vec![
            vec![user_text("kept-question")],
            vec![
                Message {
                    role: Role::Assistant,
                    parts: vec![Part::ToolCall {
                        call_id: "call-1".into(),
                        name: "lookup".into(),
                        input: r#"{"k":"secret-term"}"#.into(),
                        signature: None,
                    }],
                },
                Message {
                    role: Role::Tool,
                    parts: vec![Part::ToolResult {
                        call_id: "call-1".into(),
                        output: r#"{"v":"secret-result"}"#.into(),
                        is_error: false,
                    }],
                },
            ],
            vec![user_text("kept-followup")],
        ];
        let (plan, mut values, full_args) = slot_plan(Wire::Chat, &base, &runs, false);
        values.reverse();
        let wb = body(Wire::Chat);
        let codec = wb.window_codec().expect("chat codec");
        assert!(codec.validate(&plan, &values, &full_args));

        // Reject group 1 (the joint tool pair); verify it vanishes cleanly from rebuilt frame.
        let picked = select(&plan, &[(1, Reason::Level)]);
        let far = far_json(
            200,
            json!({ "choices": [{ "message": { "role": "assistant", "content": "ok" }, "finish_reason": "stop" }] }),
        );
        let (_, dispatches) = run_and_verify_dispatches(Wire::Chat, &cx, &picked, &values, &[far]);
        let frame = RequestFrame::read(&dispatches[0].1).expect("frame");
        assert_eq!(frame.path, "/v1/chat/completions");
        assert_eq!(dispatches[0].0.until, deadline);
        assert_eq!(dispatches[0].2, 0..1);
        assert_eq!(dispatches[0].3, vec![0]);
        let body_text = String::from_utf8(frame.body).expect("utf8");
        assert!(body_text.contains("kept-question") && body_text.contains("kept-followup"));
        assert!(!body_text.contains("secret-term") && !body_text.contains("secret-result"));

        // Keep the joint tool pair; verify full match too.
        let picked_all = select(&plan, &[]);
        let far_all = far_json(
            200,
            json!({ "choices": [{ "message": { "role": "assistant", "content": "ok" }, "finish_reason": "stop" }] }),
        );
        let (_, all_dispatches) =
            run_and_verify_dispatches(Wire::Chat, &cx, &picked_all, &values, &[far_all]);
        let all_frame = RequestFrame::read(&all_dispatches[0].1).expect("frame");
        let all_body = String::from_utf8(all_frame.body).expect("utf8");
        assert!(all_body.contains("secret-term") && all_body.contains("secret-result"));

        // Verify chat::build_request parity directly.
        let selected_req: SlotRequest = decode(&codec.project(&picked, &values).unwrap());
        let expected_wire =
            pack_model_wire::chat::build_request(&selected_req, &selected_req.limits, false)
                .expect("chat build");
        assert_eq!(
            RequestFrame::read(&dispatches[0].1).unwrap().body,
            expected_wire.body
        );
    }

    // Messages (honors MESSAGES_MAX_OUTPUT_TOKENS)
    {
        let base = base_slot(
            CallKind::Generate,
            "stand-in-messages",
            "anthropic.messages",
            Some("api.anthropic.com"),
            "/v1",
            Some(login_handle()),
            deadline,
        );
        let runs = vec![vec![user_text("keep-msg")], vec![user_text("drop-msg")]];
        let (plan, values, full_args) = slot_plan(Wire::Messages, &base, &runs, false);
        assert!(
            body(Wire::Messages)
                .window_codec()
                .unwrap()
                .validate(&plan, &values, &full_args)
        );
        let picked = select(&plan, &[(1, Reason::Level)]);
        let far = far_json(
            200,
            json!({ "content": [{ "type": "text", "text": "done" }], "stop_reason": "end_turn" }),
        );
        let (_, dispatches) =
            run_and_verify_dispatches(Wire::Messages, &cx, &picked, &values, &[far]);
        let frame = RequestFrame::read(&dispatches[0].1).unwrap();
        let json_body: serde_json::Value = serde_json::from_slice(&frame.body).unwrap();
        assert_eq!(json_body["max_tokens"], json!(1234));
        assert!(!String::from_utf8_lossy(&frame.body).contains("drop-msg"));
    }

    // Gemini
    {
        let base = base_slot(
            CallKind::Generate,
            "stand-in-gemini",
            "gemini.generate",
            Some("generativelanguage.googleapis.com"),
            "/v1beta",
            Some(login_handle()),
            deadline,
        );
        let runs = vec![vec![user_text("keep-gem")], vec![user_text("drop-gem")]];
        let (plan, values, full_args) = slot_plan(Wire::Gemini, &base, &runs, false);
        assert!(
            body(Wire::Gemini)
                .window_codec()
                .unwrap()
                .validate(&plan, &values, &full_args)
        );
        let picked = select(&plan, &[(1, Reason::Level)]);
        let far = far_json(
            200,
            json!({ "candidates": [{ "content": { "parts": [{ "text": "ok" }] }, "finishReason": "STOP" }] }),
        );
        run_and_verify_dispatches(Wire::Gemini, &cx, &picked, &values, &[far]);
    }

    // Responses
    {
        let base = base_slot(
            CallKind::Generate,
            "stand-in-responses",
            "openai.responses",
            Some("api.openai.com"),
            "/v1",
            Some(login_handle()),
            deadline,
        );
        let runs = vec![vec![user_text("keep-resp")], vec![user_text("drop-resp")]];
        let (plan, values, full_args) = slot_plan(Wire::Responses, &base, &runs, false);
        assert!(
            body(Wire::Responses)
                .window_codec()
                .unwrap()
                .validate(&plan, &values, &full_args)
        );
        let picked = select(&plan, &[(1, Reason::Level)]);
        let far = far_json(
            200,
            json!({ "status": "completed", "output": [{ "type": "message", "content": [{ "type": "output_text", "text": "ok" }] }] }),
        );
        run_and_verify_dispatches(Wire::Responses, &cx, &picked, &values, &[far]);
    }

    // ImageOpenai, ImageGemini, ImageOpenrouter
    {
        let cases = [
            (
                Wire::ImageOpenai,
                "stand-in-img",
                "openai.image",
                "api.openai.com",
                "/v1",
                far_json(200, json!({ "data": [{ "b64_json": "AQID" }] })),
            ),
            (
                Wire::ImageGemini,
                "stand-in-gem-img",
                "gemini.image",
                "generativelanguage.googleapis.com",
                "/v1beta",
                far_json(
                    200,
                    json!({ "candidates": [{ "content": { "parts": [{ "inlineData": { "mimeType": "image/png", "data": "AQID" } }] } }] }),
                ),
            ),
            (
                Wire::ImageOpenrouter,
                "stand-in-or-img",
                "openrouter.image",
                "openrouter.ai",
                "/api/v1",
                far_json(
                    200,
                    json!({ "choices": [{ "message": { "images": [{ "image_url": { "url": "data:image/png;base64,AQID" } }] } }] }),
                ),
            ),
        ];
        for (wire, model, codec_name, host, base_path, far) in cases {
            let base = base_slot(
                CallKind::Image,
                model,
                codec_name,
                Some(host),
                base_path,
                Some(login_handle()),
                deadline,
            );
            let runs = vec![
                vec![user_text("paint a hill")],
                vec![user_text("withheld-note")],
            ];
            let (plan, values, full_args) = slot_plan(wire, &base, &runs, false);
            assert!(
                body(wire)
                    .window_codec()
                    .unwrap()
                    .validate(&plan, &values, &full_args)
            );
            let picked = select(&plan, &[(1, Reason::Level)]);
            run_and_verify_dispatches(wire, &cx, &picked, &values, &[far]);
        }
    }

    // SpeechHosted serve: openai.transcribe, openai.speech, cartesia.speech, elevenlabs.speech
    {
        let transcribe_base = base_slot(
            CallKind::Transcribe,
            "stand-in-asr",
            "openai.transcribe",
            Some("api.openai.com"),
            "/v1",
            Some(login_handle()),
            deadline,
        );
        let (plan, values, full) = slot_plan(
            Wire::SpeechHosted,
            &transcribe_base,
            &[vec![Message {
                role: Role::User,
                parts: vec![audio_part()],
            }]],
            false,
        );
        assert!(
            body(Wire::SpeechHosted)
                .window_codec()
                .unwrap()
                .validate(&plan, &values, &full)
        );
        run_and_verify_dispatches(
            Wire::SpeechHosted,
            &cx,
            &select(&plan, &[]),
            &values,
            &[far_json(200, json!({ "text": "hello" }))],
        );

        let speak_cases = [
            (
                "openai.speech",
                "api.openai.com",
                "/v1",
                None,
                far_bytes(200, vec![1, 2, 3, 4]),
            ),
            (
                "cartesia.speech",
                "api.cartesia.ai",
                "",
                Some("voice_1"),
                far_bytes(200, vec![0, 1, 2, 3]),
            ),
            (
                "elevenlabs.speech",
                "api.elevenlabs.io",
                "",
                Some("voice_2"),
                far_bytes(200, vec![0, 1, 2, 3]),
            ),
        ];
        for (codec_name, host, base_path, voice, far) in speak_cases {
            let mut base = base_slot(
                CallKind::Speak,
                "stand-in-tts",
                codec_name,
                Some(host),
                base_path,
                Some(login_handle()),
                deadline,
            );
            base.voice = voice.map(str::to_owned);
            let runs = vec![vec![user_text("say this")], vec![user_text("omit this")]];
            let (plan, values, full) = slot_plan(Wire::SpeechHosted, &base, &runs, false);
            assert!(
                body(Wire::SpeechHosted)
                    .window_codec()
                    .unwrap()
                    .validate(&plan, &values, &full)
            );
            let picked = select(&plan, &[(1, Reason::Level)]);
            let (_, dispatches) =
                run_and_verify_dispatches(Wire::SpeechHosted, &cx, &picked, &values, &[far]);
            let frame = RequestFrame::read(&dispatches[0].1).unwrap();
            assert!(!String::from_utf8_lossy(&frame.body).contains("omit this"));
        }
    }
}

fn verify_rerank_and_score() {
    let deadline = Some(Moment(800));
    let cx = act_cx(100, &[(keys::RERANK_BATCH_DOCUMENTS, Value::Int(2))]);
    for kind in [CallKind::Rerank, CallKind::Score] {
        let base = base_slot(
            kind,
            "stand-in-rerank",
            "cohere.rerank",
            Some("api.cohere.com"),
            "/v2/",
            Some(login_handle()),
            deadline,
        );
        let runs = vec![
            vec![user_text("the query")],
            vec![user_text("doc-0")],
            vec![user_text("doc-1-withheld")],
            vec![user_text("doc-2")],
            vec![user_text("doc-3-withheld")],
            vec![user_text("doc-4")],
        ];
        let (plan, values, full) = slot_plan(Wire::Rerank, &base, &runs, true);
        let wb = body(Wire::Rerank);
        let codec = wb.window_codec().unwrap();
        assert!(codec.validate(&plan, &values, &full));

        // Reject original docs 1 and 3 (plan indices 2 and 4). Surviving docs: original 0, 2, 4.
        let picked = select(&plan, &[(2, Reason::Level), (4, Reason::Level)]);
        let far0 = far_json(
            200,
            json!({ "results": [{ "index": 1, "relevance_score": 0.4 }, { "index": 0, "relevance_score": 0.9 }] }),
        );
        let far1 = far_json(
            200,
            json!({ "results": [{ "index": 0, "relevance_score": 0.2 }] }),
        );
        let (answer, dispatches) =
            run_and_verify_dispatches(Wire::Rerank, &cx, &picked, &values, &[far0.clone(), far1]);
        assert_eq!(dispatches.len(), 2);
        assert_eq!(
            (dispatches[0].2.clone(), dispatches[0].3.clone()),
            (0..2, vec![0, 2])
        );
        assert_eq!(
            (dispatches[1].2.clone(), dispatches[1].3.clone()),
            (2..3, vec![4])
        );
        assert_eq!(dispatches[0].0.until, deadline);
        assert_eq!(dispatches[1].0.until, deadline);

        // Verify exact batch_request parity and absence of withheld docs.
        let expected_b0 = pack_model_wire::rerank::batch_request(
            "stand-in-rerank",
            "the query",
            &pack_model_wire::rerank::Batch {
                offset: 0,
                documents: &["doc-0", "doc-2"],
            },
        );
        let frame0 = RequestFrame::read(&dispatches[0].1).unwrap();
        assert_eq!(frame0.path, "/v2/rerank");
        assert_eq!(frame0.body, expected_b0.body);

        // Compact SlotAnswer score indices map back via tuple positions.
        let SlotAnswer::Served { parts, terminal } = decode::<SlotAnswer>(&answer.output) else {
            panic!("expected Served");
        };
        assert_eq!(terminal.partial, None);
        assert_eq!(
            parts,
            vec![
                Part::Score {
                    index: 0,
                    score: 0.9
                },
                Part::Score {
                    index: 1,
                    score: 0.4
                },
                Part::Score {
                    index: 2,
                    score: 0.2
                },
            ]
        );
        let mut orig_positions = Vec::new();
        for d in &dispatches {
            orig_positions.extend_from_slice(&d.3);
        }
        let mapped: Vec<(usize, f32)> = parts
            .iter()
            .map(|p| match *p {
                Part::Score { index, score } => (orig_positions[index as usize], score),
                _ => panic!("expected score"),
            })
            .collect();
        assert_eq!(mapped, vec![(0, 0.9), (2, 0.4), (4, 0.2)]);

        // Missing query dependency on a document group must fail validate and project.
        let mut bad_dep_plan = plan.clone();
        bad_dep_plan.groups[1].dependencies.clear();
        assert!(!codec.validate(&bad_dep_plan, &values, &full));
        assert!(
            codec
                .project(&select(&bad_dep_plan, &[]), &values)
                .is_none()
        );

        // Query rejected -> project and window_request return None.
        let no_query = select(&plan, &[(0, Reason::Level)]);
        assert!(codec.project(&no_query, &values).is_none());
        assert!(wb.window_request(&cx, &no_query, &values, &[]).is_none());

        // All docs rejected (query only) -> project and window_request return None.
        let no_docs = select(
            &plan,
            &[
                (1, Reason::Level),
                (2, Reason::Level),
                (3, Reason::Level),
                (4, Reason::Level),
                (5, Reason::Level),
            ],
        );
        assert!(codec.project(&no_docs, &values).is_none());
        assert!(wb.window_request(&cx, &no_docs, &values, &[]).is_none());

        // Stopped on failed prior batch (non-2xx or malformed scores) -> None.
        let err_far = far_json(500, json!({ "error": "boom" }));
        assert!(
            wb.window_request(&cx, &picked, &values, &[err_far])
                .is_none()
        );
        let bad_scores = far_json(
            200,
            json!({ "results": [{ "index": 0, "relevance_score": 0.5 }] }),
        );
        assert!(
            wb.window_request(&cx, &picked, &values, &[bad_scores])
                .is_none()
        );

        // Partial/unknown semantics preserved when batch 2 is journalled -> CutAfterSend partial.
        let projected = codec.project(&picked, &values).unwrap();
        let core = RecordingCore::with_answers(vec![
            PortAnswer::Answered(far0.encode()),
            PortAnswer::Journalled(RequestKey {
                act: cx.act,
                number: 1,
            }),
        ]);
        let ans = call_entry(Wire::Rerank, &Wire::Rerank.serve(), &cx, projected, &core).unwrap();
        let SlotAnswer::Served { parts, terminal } = decode::<SlotAnswer>(&ans.output) else {
            panic!("expected partial Served");
        };
        assert_eq!(parts.len(), 2);
        assert_eq!(terminal.partial.unwrap().class, FailureClass::CutAfterSend);
    }
}

fn verify_embed() {
    let deadline = Some(Moment(900));
    let cx = act_cx(100, &[]);

    // OpenAI text batch removal
    {
        let base = base_slot(
            CallKind::Embed,
            "stand-in-embed",
            "openai.embed",
            Some("api.openai.com"),
            "/v1",
            Some(login_handle()),
            deadline,
        );
        let runs = vec![
            vec![user_text("e0")],
            vec![user_text("e1-withheld")],
            vec![user_text("e2")],
        ];
        let (plan, values, full) = slot_plan(Wire::Embed, &base, &runs, false);
        let wb = body(Wire::Embed);
        let codec = wb.window_codec().unwrap();
        assert!(codec.validate(&plan, &values, &full));

        let picked = select(&plan, &[(1, Reason::Level)]);
        let far = far_json(
            200,
            json!({ "data": [{ "index": 1, "embedding": [2.0] }, { "index": 0, "embedding": [1.0] }] }),
        );
        let (answer, dispatches) =
            run_and_verify_dispatches(Wire::Embed, &cx, &picked, &values, &[far]);
        assert_eq!(dispatches.len(), 1);
        assert_eq!(
            (dispatches[0].2.clone(), dispatches[0].3.clone()),
            (0..2, vec![0, 2])
        );
        let SlotAnswer::Served { parts, .. } = decode::<SlotAnswer>(&answer.output) else {
            panic!("expected Served");
        };
        assert_eq!(
            parts,
            vec![
                Part::Vector { values: vec![1.0] },
                Part::Vector { values: vec![2.0] }
            ]
        );
    }

    // Cohere mixed text + image: keeping mixed dispatches per item; dropping image collapses to 1 batch.
    {
        let base = base_slot(
            CallKind::Embed,
            "stand-in-cohere",
            "cohere.embed",
            Some("api.cohere.com"),
            "/v2",
            Some(login_handle()),
            deadline,
        );
        let runs = vec![
            vec![user_text("c0")],
            vec![Message {
                role: Role::User,
                parts: vec![image_part()],
            }],
            vec![user_text("c2-withheld")],
            vec![Message {
                role: Role::User,
                parts: vec![image_part()],
            }],
        ];
        let (plan, values, full) = slot_plan(Wire::Embed, &base, &runs, false);
        let wb = body(Wire::Embed);
        assert!(wb.window_codec().unwrap().validate(&plan, &values, &full));

        // Reject group 2 -> surviving [0 (text), 1 (img), 3 (img)]: 3 separate Cohere requests.
        let picked_mixed = select(&plan, &[(2, Reason::Level)]);
        let ok1 = far_json(200, json!({ "embeddings": { "float": [[0.1]] } }));
        let ok2 = far_json(200, json!({ "embeddings": { "float": [[0.2]] } }));
        let ok3 = far_json(200, json!({ "embeddings": { "float": [[0.3]] } }));
        let (_, dispatches) = run_and_verify_dispatches(
            Wire::Embed,
            &cx,
            &picked_mixed,
            &values,
            &[ok1.clone(), ok2, ok3],
        );
        assert_eq!(dispatches.len(), 3);
        assert_eq!(
            (dispatches[0].2.clone(), dispatches[0].3.clone()),
            (0..1, vec![0])
        );
        assert_eq!(
            (dispatches[1].2.clone(), dispatches[1].3.clone()),
            (1..2, vec![1])
        );
        assert_eq!(
            (dispatches[2].2.clone(), dispatches[2].3.clone()),
            (2..3, vec![3])
        );

        // Stopped on failed prior embed reply -> None.
        let bad_reply = far_json(503, json!({}));
        assert!(
            wb.window_request(&cx, &picked_mixed, &values, &[bad_reply])
                .is_none()
        );
        let wrong_count = far_json(200, json!({ "embeddings": { "float": [] } }));
        assert!(
            wb.window_request(&cx, &picked_mixed, &values, &[wrong_count])
                .is_none()
        );

        // Reject both images (groups 1 and 3) -> collapses to 1 text batch of 2 items [0, 2]!
        let picked_text_only = select(&plan, &[(1, Reason::Level), (3, Reason::Level)]);
        let ok_batch = far_json(200, json!({ "embeddings": { "float": [[1.0], [2.0]] } }));
        let (_, collapsed) =
            run_and_verify_dispatches(Wire::Embed, &cx, &picked_text_only, &values, &[ok_batch]);
        assert_eq!(collapsed.len(), 1);
        assert_eq!(
            (collapsed[0].2.clone(), collapsed[0].3.clone()),
            (0..2, vec![0, 2])
        );
        let selected_req: SlotRequest = decode(
            &wb.window_codec()
                .unwrap()
                .project(&picked_text_only, &values)
                .unwrap(),
        );
        let expected_docs = pack_model_wire::embed::EmbedShape::Cohere
            .documents(&selected_req, &selected_req.model)
            .unwrap();
        assert_eq!(expected_docs.len(), 1);
        assert_eq!(expected_docs[0].count, 2);
        assert_eq!(
            RequestFrame::read(&collapsed[0].1).unwrap().body,
            expected_docs[0].request.body
        );
    }
}

fn verify_cloner() {
    let cx = act_cx(100, &[(keys::CLONE_LOOK_PAGES_MAX, Value::Int(2))]);
    let wb = body(Wire::SpeechHosted);
    let codec = wb.window_codec().unwrap();
    let cartesia_route = Route {
        provider: "stand-in-cartesia".into(),
        codec: "cartesia.speech".into(),
        host: Some("api.cartesia.ai".into()),
        base_path: String::new(),
        login: Some(login_handle()),
    };

    // clone_make (atomic group with multiple clips)
    let make = CloneMake {
        act: synth_id("make.act"),
        provider: Name::new("stand_in_provider"),
        route: cartesia_route.clone(),
        name: "stand-in-voice".into(),
        language: "en".into(),
        clips: vec![
            Clip {
                media_type: "audio/mpeg".into(),
                audio: vec![1, 2, 3],
                words: "one".into(),
            },
            Clip {
                media_type: "audio/mpeg".into(),
                audio: vec![4, 5, 6],
                words: "two".into(),
            },
        ],
    };
    let (make_plan, make_values, make_full) = atomic_plan(
        Wire::SpeechHosted.clone_entry("clone_make"),
        form_names::CLONE_MAKE,
        &make,
    );
    assert!(codec.validate(&make_plan, &make_values, &make_full));
    let make_picked = select(&make_plan, &[]);
    let (_, make_dispatches) = run_and_verify_dispatches(
        Wire::SpeechHosted,
        &cx,
        &make_picked,
        &make_values,
        &[far_json(200, json!({ "id": "voice-99" }))],
    );
    assert_eq!(
        make_dispatches[0].0.operation,
        Wire::SpeechHosted.name("provider.send")
    );
    assert_eq!(make_dispatches[0].0.until, None);
    let expected_clone = speech_hosted::clone_request(
        speech_hosted::HostedWire::Cartesia,
        &make.name,
        &make.language,
        &speech_hosted::act_marker(&make.act),
        &make.clips,
    )
    .unwrap();
    assert_eq!(
        RequestFrame::read(&make_dispatches[0].1).unwrap().body,
        expected_clone.body
    );

    // Journalled clone_make keeps Making semantics.
    let journal_core = RecordingCore::with_answers(vec![PortAnswer::Journalled(RequestKey {
        act: cx.act,
        number: 0,
    })]);
    let ans = call_entry(
        Wire::SpeechHosted,
        &Wire::SpeechHosted.clone_entry("clone_make"),
        &cx,
        make_full.clone(),
        &journal_core,
    )
    .unwrap();
    assert_eq!(
        decode::<CloneMade>(&ans.output),
        CloneMade {
            provider_voice_id: None,
            state: TargetState::Making
        }
    );

    // clone_look secondary reads with Cartesia pagination + CLONE_LOOK_PAGES_MAX bound.
    let look = CloneLook {
        act: make.act,
        provider: Name::new("stand_in_provider"),
        route: cartesia_route.clone(),
    };
    let marker = speech_hosted::act_marker(&look.act);
    let (look_plan, look_values, look_full) = atomic_plan(
        Wire::SpeechHosted.clone_entry("clone_look"),
        form_names::CLONE_LOOK,
        &look,
    );
    assert!(codec.validate(&look_plan, &look_values, &look_full));
    let look_picked = select(&look_plan, &[]);
    let page0 = far_json(
        200,
        json!({ "data": [{ "id": "voice-a", "description": "other" }], "has_more": true }),
    );
    let page1 = far_json(
        200,
        json!({ "data": [{ "id": "voice-b", "description": marker }], "has_more": false }),
    );
    let (look_ans, look_dispatches) = run_and_verify_dispatches(
        Wire::SpeechHosted,
        &cx,
        &look_picked,
        &look_values,
        &[page0.clone(), page1],
    );
    assert_eq!(look_dispatches.len(), 2);
    assert_eq!(
        look_dispatches[0].0.operation,
        Wire::SpeechHosted.name("provider.read")
    );
    assert_eq!(
        look_dispatches[1].0.operation,
        Wire::SpeechHosted.name("provider.read")
    );
    assert_eq!(
        (look_dispatches[1].2.clone(), look_dispatches[1].3.clone()),
        (0..1, vec![0])
    );
    assert_eq!(
        decode::<CloneSeen>(&look_ans.output),
        CloneSeen::Made {
            provider_voice_id: "voice-b".into(),
            state: TargetState::Verified
        }
    );
    let expected_page1 =
        speech_hosted::look_request(speech_hosted::HostedWire::Cartesia, Some("voice-a")).unwrap();
    assert_eq!(
        RequestFrame::read(&look_dispatches[1].1).unwrap().query,
        expected_page1.query
    );

    // Reached CLONE_LOOK_PAGES_MAX (2) even if page 2 says has_more=true -> None!
    let page1_more = far_json(
        200,
        json!({ "data": [{ "id": "voice-b", "description": "other" }], "has_more": true }),
    );
    assert!(
        wb.window_request(
            &cx,
            &look_picked,
            &look_values,
            &[page0.clone(), page1_more]
        )
        .is_none()
    );
    // Page 0 error -> stops immediately.
    assert!(
        wb.window_request(&cx, &look_picked, &look_values, &[far_json(500, json!({}))])
            .is_none()
    );

    // clone_delete + journalled semantics.
    let delete = CloneDelete {
        provider: Name::new("stand_in_provider"),
        route: cartesia_route.clone(),
        provider_voice_id: "voice-b".into(),
        act: synth_id("drop.act"),
    };
    let (del_plan, del_values, del_full) = atomic_plan(
        Wire::SpeechHosted.clone_entry("clone_delete"),
        form_names::CLONE_DELETE,
        &delete,
    );
    assert!(codec.validate(&del_plan, &del_values, &del_full));
    let del_picked = select(&del_plan, &[]);
    let (_, del_dispatches) = run_and_verify_dispatches(
        Wire::SpeechHosted,
        &cx,
        &del_picked,
        &del_values,
        &[far_json(200, json!({}))],
    );
    assert_eq!(
        del_dispatches[0].0.operation,
        Wire::SpeechHosted.name("provider.delete")
    );
    let expected_del =
        speech_hosted::delete_request(speech_hosted::HostedWire::Cartesia, "voice-b").unwrap();
    assert_eq!(
        RequestFrame::read(&del_dispatches[0].1).unwrap().path,
        expected_del.path
    );

    let del_journal = RecordingCore::with_answers(vec![PortAnswer::Journalled(RequestKey {
        act: cx.act,
        number: 2,
    })]);
    let del_ans = call_entry(
        Wire::SpeechHosted,
        &Wire::SpeechHosted.clone_entry("clone_delete"),
        &cx,
        del_full,
        &del_journal,
    )
    .unwrap();
    assert_eq!(
        decode::<CloneDeleted>(&del_ans.output),
        CloneDeleted { deleted: false }
    );

    // No-login checks on cloner: window_request returns None and call refuses without port calls.
    let mut no_login_make = make;
    no_login_make.route.login = None;
    let (nl_plan, nl_values, nl_full) = atomic_plan(
        Wire::SpeechHosted.clone_entry("clone_make"),
        form_names::CLONE_MAKE,
        &no_login_make,
    );
    assert!(
        wb.window_request(&cx, &select(&nl_plan, &[]), &nl_values, &[])
            .is_none()
    );
    let empty_core = RecordingCore::with_answers(Vec::new());
    assert!(
        call_entry(
            Wire::SpeechHosted,
            &Wire::SpeechHosted.clone_entry("clone_make"),
            &cx,
            nl_full,
            &empty_core,
        )
        .is_err()
    );
    assert!(empty_core.calls.borrow().is_empty());

    // No-login checks on clone_look and clone_delete too.
    let mut nl_look = look.clone();
    nl_look.route.login = None;
    let (nll_plan, nll_values, _) = atomic_plan(
        Wire::SpeechHosted.clone_entry("clone_look"),
        form_names::CLONE_LOOK,
        &nl_look,
    );
    assert!(
        wb.window_request(&cx, &select(&nll_plan, &[]), &nll_values, &[])
            .is_none()
    );

    let mut nl_del = delete.clone();
    nl_del.route.login = None;
    let (nld_plan, nld_values, _) = atomic_plan(
        Wire::SpeechHosted.clone_entry("clone_delete"),
        form_names::CLONE_DELETE,
        &nl_del,
    );
    assert!(
        wb.window_request(&cx, &select(&nld_plan, &[]), &nld_values, &[])
            .is_none()
    );

    // Multi-group cloner plan is rejected (cloner arguments must be one atomic group).
    let mut split_cloner = make_plan.clone();
    split_cloner.groups.push(Group {
        part: form_names::CLONE_MAKE,
        occurrence: 1,
        root: Input::Ingress(1),
        dependencies: Vec::new(),
    });
    let mut split_values = make_values.clone();
    split_values.push((Input::Ingress(1), make_full.clone()));
    assert!(!codec.validate(&split_cloner, &split_values, &make_full));
}

fn verify_exact_field_comparison_and_refusals() {
    let cx = act_cx(100, &[]);
    let base = base_slot(
        CallKind::Generate,
        "stand-in-chat",
        "openai.chat",
        Some("api.openai.com"),
        "/v1",
        Some(login_handle()),
        Some(Moment(500)),
    );
    let (plan, values, full) = slot_plan(Wire::Chat, &base, &[vec![user_text("hello")]], false);
    let wb = body(Wire::Chat);
    let codec = wb.window_codec().unwrap();
    let picked = select(&plan, &[]);
    let expected = wb
        .window_request(&cx, &picked, &values, &[])
        .expect("expected");
    assert!(wb.matches_window_request(&cx, &picked, &values, &[], &expected));

    // Mutate every PortCall field.
    let mut bad = expected.clone();
    bad.0.port = Name::new("other.port");
    assert!(!wb.matches_window_request(&cx, &picked, &values, &[], &bad));

    let mut bad = expected.clone();
    bad.0.operation = Wire::Chat.name("provider.read");
    assert!(!wb.matches_window_request(&cx, &picked, &values, &[], &bad));

    let mut bad = expected.clone();
    bad.0.filler = Some(Name::new("wire_chat"));
    assert!(!wb.matches_window_request(&cx, &picked, &values, &[], &bad));

    let mut bad = expected.clone();
    bad.0.at = Some(Place::whole_world(synth_id("other.world")));
    assert!(!wb.matches_window_request(&cx, &picked, &values, &[], &bad));

    let mut bad = expected.clone();
    bad.0.until = None;
    assert!(!wb.matches_window_request(&cx, &picked, &values, &[], &bad));

    // Mutate every RequestFrame field (including body whitespace equivalence and header/query order).
    let orig_frame = RequestFrame::read(&expected.1).unwrap();
    let mutate_frame = |mutator: fn(&mut RequestFrame)| {
        let mut frame = orig_frame.clone();
        mutator(&mut frame);
        let candidate = (
            expected.0.clone(),
            frame.encode(),
            expected.2.clone(),
            expected.3.clone(),
        );
        assert!(!wb.matches_window_request(&cx, &picked, &values, &[], &candidate));
    };
    mutate_frame(|f| f.host = "other.example.com".into());
    mutate_frame(|f| f.method = "GET".into());
    mutate_frame(|f| f.path = "/v1/models".into());
    mutate_frame(|f| f.query.push(("k".into(), "v".into())));
    mutate_frame(|f| f.headers.push(("x-extra".into(), "1".into())));
    mutate_frame(|f| f.body.push(b' '));
    mutate_frame(|f| f.login = None);
    mutate_frame(|f| {
        f.login = Some(LoginUse {
            login: synth_id("login.alpha"),
            account: synth_id("account.alpha"),
            destination: Destination {
                host: "api.openai.com".into(),
                subdomains: true,
            },
        });
    });
    mutate_frame(|f| f.look_up = Some(LookUpFrame::default()));

    // Mutate range and positions.
    let mut bad = expected.clone();
    bad.2 = 0..2;
    assert!(!wb.matches_window_request(&cx, &picked, &values, &[], &bad));
    let mut bad = expected.clone();
    bad.3 = vec![1];
    assert!(!wb.matches_window_request(&cx, &picked, &values, &[], &bad));

    // Query pair order sensitivity on Cartesia look_request.
    let look = CloneLook {
        act: synth_id("look.order"),
        provider: Name::new("stand_in_provider"),
        route: Route {
            provider: "stand-in-cartesia".into(),
            codec: "cartesia.speech".into(),
            host: Some("api.cartesia.ai".into()),
            base_path: String::new(),
            login: Some(login_handle()),
        },
    };
    let (lp, lv, _) = atomic_plan(
        Wire::SpeechHosted.clone_entry("clone_look"),
        form_names::CLONE_LOOK,
        &look,
    );
    let ls = select(&lp, &[]);
    let look_wb = body(Wire::SpeechHosted);
    let look_exp = look_wb.window_request(&cx, &ls, &lv, &[]).unwrap();
    let mut look_frame = RequestFrame::read(&look_exp.1).unwrap();
    assert!(look_frame.query.len() >= 2);
    look_frame.query.reverse();
    let swapped = (
        look_exp.0.clone(),
        look_frame.encode(),
        look_exp.2.clone(),
        look_exp.3.clone(),
    );
    assert!(!look_wb.matches_window_request(&cx, &ls, &lv, &[], &swapped));

    // Expired deadline -> window_request None, call returns Timeout with 0 port calls.
    let late_cx = act_cx(500, &[]);
    assert!(wb.window_request(&late_cx, &picked, &values, &[]).is_none());
    let zero_core = RecordingCore::with_answers(Vec::new());
    let timeout_ans = call_entry(
        Wire::Chat,
        &Wire::Chat.serve(),
        &late_cx,
        full.clone(),
        &zero_core,
    )
    .unwrap();
    assert!(matches!(
        decode::<SlotAnswer>(&timeout_ans.output),
        SlotAnswer::Failed(f) if f.class == FailureClass::Timeout
    ));
    assert!(zero_core.calls.borrow().is_empty());

    // Undeclared host -> window_request None, call returns RouteRefused with 0 port calls.
    let bad_host = base_slot(
        CallKind::Generate,
        "stand-in-chat",
        "openai.chat",
        Some("undeclared.example.com"),
        "/v1",
        Some(login_handle()),
        None,
    );
    let (hp, hv, hf) = slot_plan(Wire::Chat, &bad_host, &[vec![user_text("hi")]], false);
    assert!(
        wb.window_request(&cx, &select(&hp, &[]), &hv, &[])
            .is_none()
    );
    let route_ans = call_entry(Wire::Chat, &Wire::Chat.serve(), &cx, hf, &zero_core).unwrap();
    assert!(matches!(
        decode::<SlotAnswer>(&route_ans.output),
        SlotAnswer::Failed(f) if f.class == FailureClass::RouteRefused
    ));
    assert!(zero_core.calls.borrow().is_empty());

    // Unknown send outcome preserved (`gate.send_not_confirmed` -> CutAfterSend).
    let unconfirmed = RecordingCore::with_answers(vec![PortAnswer::Refused(Refusal::new(
        Name::new("gate.send_not_confirmed"),
        "uncertain",
    ))]);
    let cut_ans = call_entry(
        Wire::Chat,
        &Wire::Chat.serve(),
        &cx,
        full.clone(),
        &unconfirmed,
    )
    .unwrap();
    assert!(matches!(
        decode::<SlotAnswer>(&cut_ans.output),
        SlotAnswer::Failed(f) if f.class == FailureClass::CutAfterSend
    ));

    // Validation tamper rejections: trailing byte, conflicting values, split tool pair, mismatched non-message field.
    let mut trailing = full.clone();
    trailing.push(0);
    assert!(!codec.validate(&plan, &values, &trailing));

    let mut conflicting = values.clone();
    conflicting.push((Input::Ingress(0), trailing));
    assert!(!codec.validate(&plan, &conflicting, &full));
    assert!(codec.project(&picked, &conflicting).is_none());

    // Duplicate identical Input key and extra unreferenced Input key are rejected.
    let mut dup_same = values.clone();
    dup_same.push(values[0].clone());
    assert!(!codec.validate(&plan, &dup_same, &full));
    assert!(codec.project(&picked, &dup_same).is_none());

    let mut extra_input = values.clone();
    extra_input.push((Input::Ingress(99), values[0].1.clone()));
    assert!(!codec.validate(&plan, &extra_input, &full));
    assert!(codec.project(&picked, &extra_input).is_none());

    // No-login send on serve preserves login: None and rejects injected login.
    let no_login_chat = base_slot(
        CallKind::Generate,
        "stand-in-chat",
        "openai.chat",
        Some("api.openai.com"),
        "/v1",
        None,
        None,
    );
    let (nlp, nlv, _) = slot_plan(Wire::Chat, &no_login_chat, &[vec![user_text("hi")]], false);
    let nl_picked = select(&nlp, &[]);
    let nl_exp = wb.window_request(&cx, &nl_picked, &nlv, &[]).unwrap();
    let mut nl_frame = RequestFrame::read(&nl_exp.1).unwrap();
    assert!(nl_frame.login.is_none());
    nl_frame.login = Some(LoginUse {
        login: synth_id("login.alpha"),
        account: synth_id("account.alpha"),
        destination: Destination {
            host: "api.openai.com".into(),
            subdomains: false,
        },
    });
    let nl_bad = (
        nl_exp.0.clone(),
        nl_frame.encode(),
        nl_exp.2.clone(),
        nl_exp.3.clone(),
    );
    assert!(!wb.matches_window_request(&cx, &nl_picked, &nlv, &[], &nl_bad));

    // Cross-vendor host mismatch on SpeechHosted and Embed is rejected.
    let wrong_host_tts = base_slot(
        CallKind::Speak,
        "stand-in-tts",
        "cartesia.speech",
        Some("api.openai.com"),
        "",
        Some(login_handle()),
        None,
    );
    let (whp, whv, _) = slot_plan(
        Wire::SpeechHosted,
        &wrong_host_tts,
        &[vec![user_text("say")]],
        false,
    );
    assert!(
        body(Wire::SpeechHosted)
            .window_request(&cx, &select(&whp, &[]), &whv, &[])
            .is_none()
    );

    // Split tool pair across two groups must be rejected.
    let split_runs = vec![
        vec![Message {
            role: Role::Assistant,
            parts: vec![Part::ToolCall {
                call_id: "c1".into(),
                name: "f".into(),
                input: "{}".into(),
                signature: None,
            }],
        }],
        vec![Message {
            role: Role::Tool,
            parts: vec![Part::ToolResult {
                call_id: "c1".into(),
                output: "{}".into(),
                is_error: false,
            }],
        }],
    ];
    let (sp, sv, sf) = slot_plan(Wire::Chat, &base, &split_runs, false);
    assert!(!codec.validate(&sp, &sv, &sf));
    assert!(
        codec
            .project(&select(&sp, &[(0, Reason::Level)]), &sv)
            .is_none()
    );
    assert!(
        codec
            .project(&select(&sp, &[(1, Reason::Level)]), &sv)
            .is_none()
    );

    verify_embed_split_tool_and_orphaned_tool_refusals(&cx);
    verify_empty_message_wrapper_refusals(&cx, &base);

    // Mismatched non-message field across groups must be rejected.
    let (mp, mut mv, mf) = slot_plan(
        Wire::Chat,
        &base,
        &[vec![user_text("a")], vec![user_text("b")]],
        false,
    );
    let mut other_req: SlotRequest = decode(&mv[1].1);
    other_req.model = "tampered-model".into();
    mv[1].1 = encode(&other_req);
    assert!(!codec.validate(&mp, &mv, &mf));
}

fn verify_embed_split_tool_and_orphaned_tool_refusals(cx: &ActContext) {
    let embed_base = base_slot(
        CallKind::Embed,
        "stand-in-embed",
        "openai.embed",
        Some("api.openai.com"),
        "/v1",
        Some(login_handle()),
        Some(Moment(500)),
    );
    let split_embed_runs = vec![
        vec![Message {
            role: Role::Assistant,
            parts: vec![Part::ToolCall {
                call_id: "c1".into(),
                name: "f".into(),
                input: "{}".into(),
                signature: None,
            }],
        }],
        vec![Message {
            role: Role::Tool,
            parts: vec![Part::ToolResult {
                call_id: "c1".into(),
                output: "{}".into(),
                is_error: false,
            }],
        }],
    ];
    let (ep, ev, ef) = slot_plan(Wire::Embed, &embed_base, &split_embed_runs, false);
    let embed_wb = body(Wire::Embed);
    let embed_codec = embed_wb.window_codec().unwrap();
    let keep_all = select(&ep, &[]);
    let drop_call = select(&ep, &[(0, Reason::Level)]);
    let drop_result = select(&ep, &[(1, Reason::Level)]);
    assert!(!embed_codec.validate(&ep, &ev, &ef));
    assert!(embed_codec.project(&keep_all, &ev).is_none());
    assert!(embed_codec.project(&drop_call, &ev).is_none());
    assert!(embed_codec.project(&drop_result, &ev).is_none());
    assert!(embed_codec.project(&drop_call, &[ev[1].clone()]).is_none());
    assert!(
        embed_codec
            .project(&drop_result, &[ev[0].clone()])
            .is_none()
    );
    assert!(embed_wb.window_request(cx, &drop_call, &ev, &[]).is_none());
    assert!(
        embed_wb
            .window_request(cx, &drop_result, &ev, &[])
            .is_none()
    );

    // Cohere embed mixing a text fragment with an orphaned ToolResult must also fail closed.
    let cohere_base = base_slot(
        CallKind::Embed,
        "stand-in-cohere",
        "cohere.embed",
        Some("api.cohere.com"),
        "/v2",
        Some(login_handle()),
        Some(Moment(500)),
    );
    let mixed_orphan_runs = vec![vec![user_text("keep")], split_embed_runs[1].clone()];
    let (mp, mv, mf) = slot_plan(Wire::Embed, &cohere_base, &mixed_orphan_runs, false);
    assert!(!embed_codec.validate(&mp, &mv, &mf));
    assert!(embed_codec.project(&select(&mp, &[]), &mv).is_none());
    assert!(
        embed_codec
            .project(&select(&mp, &[(0, Reason::Level)]), &mv)
            .is_none()
    );
    assert!(
        embed_wb
            .window_request(cx, &select(&mp, &[(0, Reason::Level)]), &mv, &[])
            .is_none()
    );
}

fn verify_empty_message_wrapper_refusals(cx: &ActContext, chat_base: &SlotRequest) {
    let chat_wb = body(Wire::Chat);
    let chat_codec = chat_wb.window_codec().unwrap();

    // Group 0 is an empty wrapper and group 1 is the sole text-bearing group.
    // Withholding group 1 must produce no payload / rejection rather than an empty-wrapper request.
    let wrapper_runs = vec![
        vec![Message {
            role: Role::User,
            parts: Vec::new(),
        }],
        vec![user_text("withheld-secret")],
    ];
    let (wp, wv, wf) = slot_plan(Wire::Chat, chat_base, &wrapper_runs, false);
    let only_wrapper = select(&wp, &[(1, Reason::Level)]);
    assert!(!chat_codec.validate(&wp, &wv, &wf));
    let mut only_text = chat_base.clone();
    only_text.messages = vec![user_text("withheld-secret")];
    assert!(!chat_codec.validate(&wp, &wv, &encode(&only_text)));
    assert!(chat_codec.project(&only_wrapper, &wv).is_none());
    assert!(
        chat_codec
            .project(&only_wrapper, &[wv[0].clone()])
            .is_none()
    );
    assert!(
        chat_wb
            .window_request(cx, &only_wrapper, &wv, &[])
            .is_none()
    );
    assert!(chat_codec.project(&select(&wp, &[]), &wv).is_none());

    // Single-group empty wrappers across all roles are rejected.
    for role in [Role::System, Role::User, Role::Assistant, Role::Tool] {
        let (ep, ev, ef) = slot_plan(
            Wire::Chat,
            chat_base,
            &[vec![Message {
                role,
                parts: Vec::new(),
            }]],
            false,
        );
        let picked = select(&ep, &[]);
        assert!(!chat_codec.validate(&ep, &ev, &ef));
        assert!(chat_codec.project(&picked, &ev).is_none());
        assert!(chat_wb.window_request(cx, &picked, &ev, &[]).is_none());
    }

    // A group mixing an empty wrapper with a text message drops the empty wrapper and keeps the payload.
    let mixed_wrapper = vec![vec![
        Message {
            role: Role::User,
            parts: Vec::new(),
        },
        user_text("kept"),
    ]];
    let (mp, mv, mf) = slot_plan(Wire::Chat, chat_base, &mixed_wrapper, false);
    let picked = select(&mp, &[]);
    assert!(!chat_codec.validate(&mp, &mv, &mf));
    let mut expected_kept = chat_base.clone();
    expected_kept.messages = vec![user_text("kept")];
    let projected = chat_codec
        .project(&picked, &mv)
        .expect("mixed wrapper projects retained text");
    let projected_slot: SlotRequest = decode(&projected);
    assert_eq!(projected_slot.messages, vec![user_text("kept")]);
    assert_eq!(projected_slot, expected_kept);
    assert!(chat_codec.validate(&mp, &mv, &encode(&expected_kept)));
    let (_, frame_bytes, range, positions) = chat_wb
        .window_request(cx, &picked, &mv, &[])
        .expect("mixed wrapper rebuilds request");
    assert_eq!(range, 0..1);
    assert_eq!(positions, vec![0]);
    let frame = RequestFrame::read(&frame_bytes).expect("request frame");
    let expected_wire =
        pack_model_wire::chat::build_request(&expected_kept, &expected_kept.limits, false)
            .expect("expected chat wire request");
    assert_eq!(frame.body, expected_wire.body);

    // Duplicate call_id across two otherwise closed tool-pair groups is rejected on projection.
    let closed_pair = vec![
        Message {
            role: Role::Assistant,
            parts: vec![Part::ToolCall {
                call_id: "dup-1".into(),
                name: "f".into(),
                input: "{}".into(),
                signature: None,
            }],
        },
        Message {
            role: Role::Tool,
            parts: vec![Part::ToolResult {
                call_id: "dup-1".into(),
                output: "{}".into(),
                is_error: false,
            }],
        },
    ];
    let (dp, dv, df) = slot_plan(
        Wire::Chat,
        chat_base,
        &[closed_pair.clone(), closed_pair],
        false,
    );
    assert!(!chat_codec.validate(&dp, &dv, &df));
    assert!(chat_codec.project(&select(&dp, &[]), &dv).is_none());
    assert!(
        chat_codec
            .project(&select(&dp, &[(1, Reason::Level)]), &dv)
            .is_some()
    );
}

fn verify_unserved_and_async_wires() {
    let cx = act_cx(100, &[]);
    let cases = [
        (Wire::SystemOne, CallKind::Tag, "system_one.pack"),
        (
            Wire::SpeechSoniox,
            CallKind::Transcribe,
            "soniox.transcribe",
        ),
        (Wire::SpeechVoxcpm2, CallKind::Speak, "voxcpm2.speech"),
        (Wire::SpeechIrodori, CallKind::Speak, "irodori.speech"),
        (Wire::ImageComfyui, CallKind::Image, "comfyui.image"),
    ];
    for (wire, kind, codec_name) in cases {
        let wb = body(wire);
        assert!(
            wb.window_codec().is_none(),
            "{wire:?} has no fixed window codec"
        );
        let base = base_slot(
            kind,
            "stand-in-model",
            codec_name,
            Some("models.example.com"),
            "",
            Some(login_handle()),
            None,
        );
        let (plan, values, full) = slot_plan(wire, &base, &[vec![user_text("payload")]], false);
        let picked = select(&plan, &[]);
        assert!(
            wb.window_request(&cx, &picked, &values, &[]).is_none(),
            "{wire:?} yields None"
        );
        let core = RecordingCore::with_answers(Vec::new());
        let _ = call_entry(wire, &wire.serve(), &cx, full, &core);
        assert!(
            core.calls.borrow().is_empty(),
            "{wire:?} sends no outside frame"
        );
    }
}

#[test]
fn wire_rebuilds_each_selected_request() {
    verify_single_request_wires();
    verify_rerank_and_score();
    verify_embed();
    verify_cloner();
    verify_exact_field_comparison_and_refusals();
    verify_unserved_and_async_wires();
}

fn empty_message(role: Role) -> Message {
    Message {
        role,
        parts: Vec::new(),
    }
}

fn assert_chat_rebuilds_only(
    cx: &ActContext,
    selection: &Selection<'_>,
    values: &[(Input, Vec<u8>)],
    expected: &SlotRequest,
) -> Vec<u8> {
    let chat_wb = body(Wire::Chat);
    let chat_codec = chat_wb.window_codec().expect("chat codec");
    let projected = chat_codec
        .project(selection, values)
        .expect("chat selection projects non-empty messages");
    assert_eq!(decode::<SlotRequest>(&projected), *expected);
    let (_, frame_bytes, range, positions) = chat_wb
        .window_request(cx, selection, values, &[])
        .expect("chat selection rebuilds wire request");
    assert_eq!(range, 0..1);
    assert_eq!(positions, vec![0]);
    let frame = RequestFrame::read(&frame_bytes).expect("request frame");
    let expected_wire = pack_model_wire::chat::build_request(expected, &expected.limits, false)
        .expect("expected chat wire request");
    assert_eq!(frame.body, expected_wire.body);
    frame.body
}

fn verify_chat_single_run_drops_all_empty_wrappers(cx: &ActContext, chat_base: &SlotRequest) {
    let chat_wb = body(Wire::Chat);
    let chat_codec = chat_wb.window_codec().expect("chat codec");
    let sys_msg = Message {
        role: Role::System,
        parts: vec![text_part("system-guidance")],
    };
    let ask_msg = user_text("selected-question");
    let call_msg = Message {
        role: Role::Assistant,
        parts: vec![Part::ToolCall {
            call_id: "call-1".into(),
            name: "lookup".into(),
            input: r#"{"item":"alpha"}"#.into(),
            signature: None,
        }],
    };
    let result_msg = Message {
        role: Role::Tool,
        parts: vec![Part::ToolResult {
            call_id: "call-1".into(),
            output: r#"{"found":true}"#.into(),
            is_error: false,
        }],
    };
    let reply_msg = Message {
        role: Role::Assistant,
        parts: vec![text_part("selected-answer")],
    };
    let mixed_run = vec![
        empty_message(Role::System),
        sys_msg.clone(),
        empty_message(Role::User),
        ask_msg.clone(),
        empty_message(Role::Assistant),
        call_msg.clone(),
        empty_message(Role::Tool),
        result_msg.clone(),
        reply_msg.clone(),
        empty_message(Role::User),
    ];
    let kept = vec![sys_msg, ask_msg, call_msg, result_msg, reply_msg];
    let mut expected = chat_base.clone();
    expected.messages = kept;

    let (plan, values, raw_frame) = slot_plan(Wire::Chat, chat_base, &[mixed_run], false);
    assert!(!chat_codec.validate(&plan, &values, &raw_frame));
    assert!(chat_codec.validate(&plan, &values, &encode(&expected)));
    let body_bytes = assert_chat_rebuilds_only(cx, &select(&plan, &[]), &values, &expected);
    let body_json: serde_json::Value = serde_json::from_slice(&body_bytes).expect("chat json");
    let wire_messages = body_json["messages"].as_array().expect("messages array");
    let roles: Vec<&str> = wire_messages
        .iter()
        .map(|item| item["role"].as_str().expect("message role"))
        .collect();
    assert_eq!(
        roles,
        vec!["system", "user", "assistant", "tool", "assistant"]
    );
    assert_eq!(wire_messages[0]["content"], "system-guidance");
    assert_eq!(wire_messages[1]["content"], "selected-question");
    assert_eq!(wire_messages[2]["tool_calls"][0]["id"], "call-1");
    assert_eq!(wire_messages[3]["tool_call_id"], "call-1");
    assert_eq!(wire_messages[4]["content"], "selected-answer");
}

fn verify_chat_multigroup_mixed_and_empty_refusals(cx: &ActContext, chat_base: &SlotRequest) {
    let chat_wb = body(Wire::Chat);
    let chat_codec = chat_wb.window_codec().expect("chat codec");
    let multi_runs = vec![
        vec![
            empty_message(Role::System),
            user_text("group-0-first"),
            empty_message(Role::Assistant),
            user_text("group-0-second"),
        ],
        vec![user_text("group-1-withheld")],
        vec![user_text("group-2-kept"), empty_message(Role::Tool)],
    ];
    let (plan, values, raw_frame) = slot_plan(Wire::Chat, chat_base, &multi_runs, false);
    let mut expected_all = chat_base.clone();
    expected_all.messages = vec![
        user_text("group-0-first"),
        user_text("group-0-second"),
        user_text("group-1-withheld"),
        user_text("group-2-kept"),
    ];
    assert!(!chat_codec.validate(&plan, &values, &raw_frame));
    assert!(chat_codec.validate(&plan, &values, &encode(&expected_all)));
    assert_chat_rebuilds_only(cx, &select(&plan, &[]), &values, &expected_all);

    let mut expected_subset = chat_base.clone();
    expected_subset.messages = vec![
        user_text("group-0-first"),
        user_text("group-0-second"),
        user_text("group-2-kept"),
    ];
    let subset = select(&plan, &[(1, Reason::Level)]);
    let subset_body = assert_chat_rebuilds_only(cx, &subset, &values, &expected_subset);
    let subset_text = String::from_utf8(subset_body).expect("utf8");
    assert!(!subset_text.contains("group-1-withheld"));

    // All-empty single group across all roles is rejected.
    let all_empty_group = vec![vec![
        empty_message(Role::System),
        empty_message(Role::User),
        empty_message(Role::Assistant),
        empty_message(Role::Tool),
    ]];
    let (ap, av, af) = slot_plan(Wire::Chat, chat_base, &all_empty_group, false);
    let all_empty_sel = select(&ap, &[]);
    assert!(!chat_codec.validate(&ap, &av, &af));
    assert!(chat_codec.project(&all_empty_sel, &av).is_none());
    assert!(
        chat_wb
            .window_request(cx, &all_empty_sel, &av, &[])
            .is_none()
    );

    // Multi-group plan with an empty-only group rejects selecting that group or the whole plan.
    let empty_and_payload = vec![
        vec![empty_message(Role::User), empty_message(Role::Assistant)],
        vec![user_text("other-payload")],
    ];
    let (ep, ev, ef) = slot_plan(Wire::Chat, chat_base, &empty_and_payload, false);
    let mut payload_only = chat_base.clone();
    payload_only.messages = vec![user_text("other-payload")];
    let only_empty = select(&ep, &[(1, Reason::Level)]);
    assert!(!chat_codec.validate(&ep, &ev, &ef));
    assert!(!chat_codec.validate(&ep, &ev, &encode(&payload_only)));
    assert!(chat_codec.project(&select(&ep, &[]), &ev).is_none());
    assert!(chat_codec.project(&only_empty, &ev).is_none());
    assert!(chat_codec.project(&only_empty, &[ev[0].clone()]).is_none());
    assert!(chat_wb.window_request(cx, &only_empty, &ev, &[]).is_none());
}

fn verify_embed_and_rerank_reject_empty_wrappers(cx: &ActContext) {
    let embed_base = base_slot(
        CallKind::Embed,
        "stand-in-embed",
        "openai.embed",
        Some("api.openai.com"),
        "/v1",
        Some(login_handle()),
        Some(Moment(500)),
    );
    let embed_wb = body(Wire::Embed);
    let embed_codec = embed_wb.window_codec().expect("embed codec");
    let mut embed_kept = embed_base.clone();
    embed_kept.messages = vec![user_text("embed-doc")];
    for runs in [
        vec![vec![empty_message(Role::User)]],
        vec![vec![empty_message(Role::User), user_text("embed-doc")]],
    ] {
        let (ep, ev, ef) = slot_plan(Wire::Embed, &embed_base, &runs, false);
        let picked = select(&ep, &[]);
        assert!(!embed_codec.validate(&ep, &ev, &ef));
        assert!(!embed_codec.validate(&ep, &ev, &encode(&embed_kept)));
        assert!(embed_codec.project(&picked, &ev).is_none());
        assert!(embed_wb.window_request(cx, &picked, &ev, &[]).is_none());
    }

    let rerank_base = base_slot(
        CallKind::Rerank,
        "stand-in-rerank",
        "cohere.rerank",
        Some("api.cohere.com"),
        "/v2",
        Some(login_handle()),
        Some(Moment(500)),
    );
    let rerank_wb = body(Wire::Rerank);
    let rerank_codec = rerank_wb.window_codec().expect("rerank codec");
    let mut rerank_kept = rerank_base.clone();
    rerank_kept.messages = vec![user_text("query"), user_text("doc-0")];
    for runs in [
        vec![
            vec![empty_message(Role::User), user_text("query")],
            vec![user_text("doc-0")],
        ],
        vec![
            vec![user_text("query")],
            vec![empty_message(Role::User), user_text("doc-0")],
        ],
        vec![vec![user_text("query")], vec![empty_message(Role::User)]],
    ] {
        let (rp, rv, rf) = slot_plan(Wire::Rerank, &rerank_base, &runs, true);
        let picked = select(&rp, &[]);
        assert!(!rerank_codec.validate(&rp, &rv, &rf));
        assert!(!rerank_codec.validate(&rp, &rv, &encode(&rerank_kept)));
        assert!(rerank_codec.project(&picked, &rv).is_none());
        assert!(rerank_wb.window_request(cx, &picked, &rv, &[]).is_none());
    }
}

#[test]
fn chat_drops_empty_wrapper_and_keeps_selected_text() {
    let cx = act_cx(100, &[]);
    let mut chat_base = base_slot(
        CallKind::Generate,
        "stand-in-chat",
        "openai.chat",
        Some("api.openai.com"),
        "/v1",
        Some(login_handle()),
        Some(Moment(500)),
    );
    chat_base.tools.push(ToolSpec {
        name: "lookup".into(),
        description: "look up an item".into(),
        input_schema: r#"{"type":"object"}"#.into(),
    });
    verify_chat_single_run_drops_all_empty_wrappers(&cx, &chat_base);
    verify_chat_multigroup_mixed_and_empty_refusals(&cx, &chat_base);
    verify_embed_and_rerank_reject_empty_wrappers(&cx);
}

proptest! {
    #[test]
    fn prop_rerank_positional_mappings_survive_arbitrary_removals(
        keep in prop::collection::vec(any::<bool>(), 1..12),
        batch_size in 1i64..6,
    ) {
        prop_assume!(keep.iter().any(|&k| k));
        let cx = act_cx(100, &[(keys::RERANK_BATCH_DOCUMENTS, Value::Int(batch_size))]);
        let base = base_slot(
            CallKind::Rerank,
            "stand-in-rerank",
            "cohere.rerank",
            Some("api.cohere.com"),
            "/v2",
            Some(login_handle()),
            Some(Moment(500)),
        );
        let mut runs = vec![vec![user_text("q")]];
        let mut rejected = Vec::new();
        let mut expected_orig = Vec::new();
        for (i, &kept) in keep.iter().enumerate() {
            runs.push(vec![user_text(&format!("doc-{i}"))]);
            if kept {
                expected_orig.push(i);
            } else {
                rejected.push((i + 1, Reason::Level));
            }
        }
        let (plan, values, _) = slot_plan(Wire::Rerank, &base, &runs, true);
        let picked = select(&plan, &rejected);
        let size = usize::try_from(batch_size).unwrap();
        let fars: Vec<FarAnswer> = expected_orig
            .chunks(size)
            .map(|chunk| {
                let results: Vec<_> = (0..chunk.len())
                    .map(|idx| json!({ "index": idx, "relevance_score": 0.5 }))
                    .collect();
                far_json(200, json!({ "results": results }))
            })
            .collect();
        let (_, dispatches) = run_and_verify_dispatches(Wire::Rerank, &cx, &picked, &values, &fars);
        let mut covered = 0usize;
        let mut mapped = Vec::new();
        for (_, _, range, positions) in dispatches {
            prop_assert_eq!(range.start, covered);
            prop_assert_eq!(range.len(), positions.len());
            covered = range.end;
            mapped.extend(positions);
        }
        prop_assert_eq!(covered, expected_orig.len());
        prop_assert_eq!(mapped, expected_orig);
    }

    #[test]
    fn prop_embed_positional_mappings_survive_arbitrary_removals(
        items in prop::collection::vec((any::<bool>(), any::<bool>()), 1..10),
    ) {
        prop_assume!(items.iter().any(|&(kept, _)| kept));
        let cx = act_cx(100, &[]);
        let base = base_slot(
            CallKind::Embed,
            "stand-in-cohere",
            "cohere.embed",
            Some("api.cohere.com"),
            "/v2",
            Some(login_handle()),
            Some(Moment(500)),
        );
        let mut runs = Vec::new();
        let mut rejected = Vec::new();
        let mut expected_orig = Vec::new();
        let mut surviving_has_image = false;
        for (i, &(kept, is_image)) in items.iter().enumerate() {
            let msg = if is_image {
                Message { role: Role::User, parts: vec![image_part()] }
            } else {
                user_text(&format!("t-{i}"))
            };
            runs.push(vec![msg]);
            if kept {
                expected_orig.push(i);
                surviving_has_image |= is_image;
            } else {
                rejected.push((i, Reason::Level));
            }
        }
        let (plan, values, _) = slot_plan(Wire::Embed, &base, &runs, false);
        let picked = select(&plan, &rejected);
        let fars: Vec<FarAnswer> = if surviving_has_image {
            (0..expected_orig.len())
                .map(|_| far_json(200, json!({ "embeddings": { "float": [[0.25]] } })))
                .collect()
        } else {
            let vecs: Vec<_> = (0..expected_orig.len()).map(|_| json!([0.25])).collect();
            vec![far_json(200, json!({ "embeddings": { "float": vecs } }))]
        };
        let (_, dispatches) = run_and_verify_dispatches(Wire::Embed, &cx, &picked, &values, &fars);
        let mut covered = 0usize;
        let mut mapped = Vec::new();
        for (_, _, range, positions) in dispatches {
            prop_assert_eq!(range.start, covered);
            prop_assert_eq!(range.len(), positions.len());
            covered = range.end;
            mapped.extend(positions);
        }
        prop_assert_eq!(covered, expected_orig.len());
        prop_assert_eq!(mapped, expected_orig);
    }
}
