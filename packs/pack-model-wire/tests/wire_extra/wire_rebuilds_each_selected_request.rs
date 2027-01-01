//! Selected groups must produce the exact same HTTP request in planning and live execution.

use super::test_slot;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::leave::{Input, Plan, Selection};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ActContext, CompiledBody, FarAnswer, HeldAct, PortAnswer, RequestFrame};
use pack_model_wire::forms::*;
use pack_model_wire::{Wire, body, keys, requests, speech_hosted};
use proofs_host::decode;
use proofs_host::models::*;
use serde_json::{Value as Json, json};
use std::ops::Range;

const SECRET: &str = "a withheld part";

fn cx(at: u64) -> ActContext {
    let two = |key| (key, Value::Int(2));
    let settings = [
        two(keys::RERANK_BATCH_DOCUMENTS),
        two(keys::CLONE_LOOK_PAGES_MAX),
    ];
    call_of_a_person(Place::whole_world(id("world")), at, settings.into())
}

fn message(role: Role, parts: Vec<Part>) -> Message {
    Message { role, parts }
}

fn text(words: &str) -> Message {
    test_slot::message(Role::User, words)
}

fn image() -> Message {
    let image = ImageContent::Base64 { data: "iVBORw0KGgo=".into() };
    let media_type = "image/png".into();
    message(Role::User, vec![Part::Image { media_type, image }])
}

fn tool_call() -> Message {
    let call = Part::ToolCall {
        call_id: "1".into(),
        name: "look".into(),
        input: "{}".into(),
        signature: None,
    };
    message(Role::Assistant, vec![call])
}

fn tool_result() -> Message {
    let result = Part::ToolResult {
        call_id: "1".into(),
        output: "{}".into(),
        is_error: false,
    };
    message(Role::Tool, vec![result])
}

fn route(codec: &str, host: &str) -> Route {
    Route {
        provider: "provider".into(),
        codec: codec.into(),
        host: Some(host.into()),
        base_path: String::new(),
        login: Some(LoginHandle {
            login: id("login"),
            account: id("account"),
        }),
    }
}

fn slot(kind: CallKind, codec: &str, host: &str) -> SlotRequest {
    let mut slot = test_slot::request(kind, "model", "provider", codec);
    slot.route = route(codec, host);
    slot.deadline = Some(Moment(500));
    slot.limits = limits_not_stated();
    slot.voice = (kind == CallKind::Speak).then(|| "voice_1".into());
    slot
}

fn chat() -> SlotRequest {
    slot(CallKind::Generate, "openai.chat", "api.openai.com")
}

type Values = Vec<(Input, Vec<u8>)>;

/// The plan of `base` with each run of messages as a group of its own.
fn planned(wire: Wire, base: &SlotRequest, runs: &[Vec<Message>]) -> (Plan, Values) {
    let part = |messages: &Vec<Message>| {
        let messages = messages.clone();
        encode(&SlotRequest {
            messages,
            ..base.clone()
        })
    };
    let parts: Vec<_> = runs.iter().map(part).collect();
    let (mut plan, values) = window(wire.serve(), names::SLOT_REQUEST, &parts);
    if wire == Wire::Rerank {
        // each document hangs on the query
        for group in &mut plan.groups[1..] {
            group.dependencies = vec![Input::Ingress(0)];
        }
    }
    (plan, values)
}

fn far(status: u16, body: &Json) -> FarAnswer {
    let body = serde_json::to_vec(body).unwrap();
    FarAnswer {
        status,
        body,
        ..FarAnswer::default()
    }
}

/// Runs the kept parts through the body, the far side answering `fars`, and holds each request it sent against the
/// planner's: the body's own output, and for each request its frame and which groups it carries.
fn sent(
    wire: Wire,
    kept: &Selection<'_>,
    values: &Values,
    fars: &[FarAnswer],
) -> (Vec<u8>, Vec<(RequestFrame, Range<usize>, Vec<usize>)>) {
    let (body, cx) = (body(wire), cx(100));
    let args = body.window_codec().unwrap().project(kept, values).unwrap();
    let answers = fars.iter().map(|far| PortAnswer::Answered(far.encode()));
    let alone = BodyAlone::new(&body, cx.clone(), Rows::default(), answers);
    let output = alone.call(&kept.plan().recipe, args).unwrap().output;
    let ports = alone.ports.take();
    assert_eq!(ports.len(), fars.len(), "{wire:?}");
    let checked = ports.into_iter().enumerate().map(|(n, (call, frame, _))| {
        let planned = body.window_request(&cx, kept, values, &fars[..n]).unwrap();
        assert_eq!((&call, &frame), (&planned.0, &planned.1), "{wire:?} {n}");
        let was_sent = (call, frame, planned.2, planned.3);
        assert!(body.matches_window_request(&cx, kept, values, &fars[..n], &was_sent));
        let frame = RequestFrame::read(&was_sent.1).unwrap();
        assert!(!String::from_utf8_lossy(&frame.body).contains(SECRET));
        (frame, was_sent.2, was_sent.3)
    });
    let checked = checked.collect();
    assert_eq!(
        body.window_request(&cx, kept, values, fars),
        None,
        "{wire:?}"
    );
    (output, checked)
}

fn fixed_endpoint(wire: Wire, mut request: SlotRequest, path: &str, answer: FarAnswer) -> (Vec<Part>, Terminal) {
    let filler = body(wire);
    let held = HeldAct(id("send"));
    let responses = [PortAnswer::Held(held), PortAnswer::Answered(answer.encode())];
    let core = BodyAlone::new(&filler, cx(100), Rows::default(), responses);
    let serve = |input: &SlotRequest| core.call(&wire.serve(), encode(input)).unwrap();
    assert_eq!(serve(&request).waits_on, Some(held), "{path}");
    let reply = serve(&request);
    let [first, resumed]: [_; 2] = core.ports.take().try_into().unwrap();
    assert_eq!(first.0.operation, wire.name("provider.send"));
    assert_eq!(first, resumed, "{path}");
    let frame = RequestFrame::read(&first.1).unwrap();
    assert_eq!(frame.method, "POST");
    assert_eq!(frame.host, request.route.host.as_ref().unwrap().as_str());
    assert_eq!(frame.path, path);
    assert!(
        requests(wire).shapes.iter().any(|row| {
            row.host == frame.host
                && row.method == frame.method
                && core_secret::broker::path_matches(&row.path, &frame.path)
        }),
        "{frame:?}"
    );

    request.route.host = Some("elsewhere.example.com".into());
    let SlotAnswer::Failed(f) = decode(&serve(&request).output) else { panic!("{path}") };
    assert_eq!((f.class, f.detail.as_str()), (FailureClass::RouteRefused, "host not declared"));
    assert!(core.ports.take().is_empty());
    let SlotAnswer::Served { parts, terminal } = decode(&reply.output) else { panic!("{path}") };
    (parts, terminal)
}

#[test]
fn wire_rebuilds_each_selected_request() {
    use CallKind::{Generate, Image, Speak, Transcribe};
    use Wire::*;
    let openai = "api.openai.com";
    let google = "generativelanguage.googleapis.com";
    let choice = json!({"choices":[{"message":{"content":"ok"},"finish_reason":"stop"}]});
    let messages = json!({"content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn"});
    let said = json!({"type":"message","content":[{"type":"output_text","text":"ok"}]});
    let responses = json!({"status":"completed","output":[said]});
    let candidate = |part: Json| {
        json!({"candidates":[{
            "content":{"role":"model","parts":[part]},"finishReason":"STOP"
        }]})
    };
    let png = "iVBORw0KGgo=";
    let drawn = json!({"data":[{"b64_json":png}]});
    let inline = candidate(json!({"inlineData":{"mimeType":"image/png","data":png}}));
    let gemini = "/v1beta/models/model:generateContent";
    let sound = || json!("sound");
    for (wire, kind, codec, host, base, path, answer) in [
        (Chat, Generate, "openai.chat", openai, "/v1", "/v1/chat/completions", choice),
        (Messages, Generate, "anthropic.messages", "api.anthropic.com", "/v1", "/v1/messages", messages),
        (Gemini, Generate, "gemini.generate", google, "/v1beta", gemini, candidate(json!({"text":"ok"}))),
        (Responses, Generate, "openai.responses", openai, "/v1", "/v1/responses", responses),
        (ImageOpenai, Image, "openai.image", openai, "/v1", "/v1/images/generations", drawn.clone()),
        (ImageOpenai, Image, "openai.image", openai, "/v1", "/v1/images/edits", drawn.clone()),
        (ImageGemini, Image, "gemini.image", google, "/v1beta", gemini, inline),
        (ImageOpenrouter, Image, "openrouter.image", "openrouter.ai", "/api/v1", "/api/v1/images", drawn),
        (SpeechHosted, Speak, "openai.speech", openai, "/v1", "/v1/audio/speech", sound()),
        (SpeechHosted, Speak, "cartesia.speech", "api.cartesia.ai", "", "/tts/bytes", sound()),
        (SpeechHosted, Speak, "elevenlabs.speech", "api.elevenlabs.io", "", "/v1/text-to-speech/voice_1", sound()),
        (
            SpeechHosted,
            Transcribe,
            "openai.transcribe",
            openai,
            "/v1",
            "/v1/audio/transcriptions",
            json!({"text":"ok"}),
        ),
    ] {
        let mut selected = text("kept");
        if kind == Transcribe {
            selected.parts = vec![Part::Audio { media_type: "audio/wav".into(), data: "UklGRg==".into() }];
        } else if path.ends_with("/edits") {
            selected.parts.extend(image().parts);
        }
        let mut request = slot(kind, codec, host);
        request.route.base_path = base.into();
        let runs = [vec![selected.clone()], vec![text(SECRET)]];
        let (plan, values) = planned(wire, &request, &runs);
        let answer = far(200, &answer);
        let (reply, requests) = sent(wire, &without(&plan, &[1]), &values, std::slice::from_ref(&answer));
        let [(frame, range, groups)] = requests.as_slice() else { panic!("{wire:?}") };
        assert_eq!(range, &(0..1));
        assert_eq!(groups, &[0]);
        if kind != Transcribe {
            assert!(String::from_utf8_lossy(&frame.body).contains("kept"), "{path}");
        }
        request.messages.push(selected);
        let (parts, terminal) = fixed_endpoint(wire, request, path, answer);
        match kind {
            Image => assert_eq!(
                parts,
                [Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: png.into() } }]
            ),
            Speak => assert!(matches!(parts.as_slice(), [Part::Audio { .. }])),
            _ => assert_eq!(parts, [test_slot::text("ok")]),
        }
        assert_eq!(decode::<SlotAnswer>(&reply), SlotAnswer::Served { parts, terminal });
    }
    for wire in [SystemOne, SpeechSoniox, SpeechVoxcpm2, SpeechIrodori, ImageComfyui] {
        assert!(body(wire).window_codec().is_none(), "{wire:?}");
    }
}

#[test]
fn vector_batches_and_a_rerank_preserve_input_indices_and_usage_after_a_hold() {
    let openai = json!({"data":[{"index":1,"embedding":[2.]},{"index":0,"embedding":[1.]}],
                         "usage":{"prompt_tokens":9}});
    let cohere = json!({"embeddings":{"float":[[1.],[2.]]},"meta":{"billed_units":{"input_tokens":9}}});
    let embeddings = "/v1/embeddings";
    for (codec, host, base, path, answer) in [
        ("openai.embed", "api.openai.com", "/v1", embeddings, &openai),
        ("infinity.embed", "api.openai.com", "/v1", embeddings, &openai),
        ("jina.embed", "api.openai.com", "/v1", embeddings, &openai),
        ("cohere.embed", "api.cohere.com", "/v1", "/v1/embed", &cohere),
        ("cohere.embed", "api.cohere.com", "/v2", "/v2/embed", &cohere),
    ] {
        let mut request = slot(CallKind::Embed, codec, host);
        request.route.base_path = base.into();
        request.messages = vec![text("first"), text("second")];
        let (parts, terminal) = fixed_endpoint(Wire::Embed, request, path, far(200, answer));
        assert_eq!(parts, [1., 2.].map(|n| Part::Vector { values: vec![n] }));
        assert_eq!(terminal.usage.unwrap().input.total, 9);
    }
    let mut rank = slot(CallKind::Rerank, "cohere.rerank", "api.cohere.com");
    rank.route.base_path = "/v2".into();
    rank.messages = vec![text("query"), text("first")];
    let score = far(200, &json!({"results":[{"index":0,"relevance_score":0.5}]}));
    let (parts, _) = fixed_endpoint(Wire::Rerank, rank, "/v2/rerank", score);
    assert_eq!(parts, [Part::Score { index: 0, score: 0.5 }]);
}

#[test]
fn documents_are_batched_as_the_body_batches_what_is_left() {
    let base = slot(CallKind::Rerank, "cohere.rerank", "api.cohere.com");
    let runs = ["query", "zero", SECRET, "two", SECRET, "four"].map(|words| vec![text(words)]);
    let (plan, values) = planned(Wire::Rerank, &base, &runs);
    let kept = without(&plan, &[2, 4]);
    let scores = |scores: Json| far(200, &json!({ "results": scores }));
    let first = scores(
        json!([{ "index": 1, "relevance_score": 0.4 }, { "index": 0, "relevance_score": 0.9 }]),
    );
    let last = scores(json!([{ "index": 0, "relevance_score": 0.2 }]));
    let (_, requests) = sent(Wire::Rerank, &kept, &values, &[first, last.clone()]);
    let carried: Vec<_> = requests
        .into_iter()
        .map(|(_, range, of)| (range, of))
        .collect();
    assert_eq!(carried, [(0..2, vec![0, 2]), (2..3, vec![4])]);
    // a batch that failed, or was answered short, is the last; and there is no call with no query or no document
    let next = |kept: &Selection<'_>, prior: &[FarAnswer]| {
        body(Wire::Rerank).window_request(&cx(100), kept, &values, prior)
    };
    for failed in [far(500, &json!({})), last] {
        assert_eq!(next(&kept, &[failed]), None);
    }
    for withheld in [&[0][..], &[1, 2, 3, 4, 5]] {
        assert_eq!(next(&without(&plan, withheld), &[]), None);
    }

    let base = slot(CallKind::Embed, "cohere.embed", "api.cohere.com");
    let runs = [
        vec![text("zero")],
        vec![image()],
        vec![text(SECRET)],
        vec![text("three")],
    ];
    let (plan, values) = planned(Wire::Embed, &base, &runs);
    let vectors = |n: usize| far(200, &json!({ "embeddings": { "float": vec![[0.5]; n] } }));
    let (_, requests) = sent(
        Wire::Embed,
        &without(&plan, &[2]),
        &values,
        &[vectors(1), vectors(1), vectors(1)],
    );
    assert_eq!(requests[2].2, [3]);
    let (_, requests) = sent(
        Wire::Embed,
        &without(&plan, &[1, 2]),
        &values,
        &[vectors(2)],
    );
    assert_eq!((&requests[0].1, &requests[0].2), (&(0..2), &vec![0, 3]));
}

#[test]
fn a_cloned_voice_is_made_looked_for_page_by_page_and_deleted_as_planned() {
    let wire = Wire::SpeechHosted;
    let (provider, act) = (Name::new("provider"), id("the make"));
    let route = route("cartesia.speech", "api.cartesia.ai");
    let clip = Clip {
        media_type: "audio/mpeg".into(),
        audio: vec![1, 2, 3],
        words: "one".into(),
    };
    let make = CloneMake {
        act,
        provider: provider.clone(),
        route: route.clone(),
        name: "voice".into(),
        language: "en".into(),
        clips: vec![clip],
    };
    let look = CloneLook {
        act,
        provider: provider.clone(),
        route: route.clone(),
    };
    let delete = CloneDelete {
        act,
        provider,
        route,
        provider_voice_id: "b".into(),
    };
    let page = |id: &str, marker: &str, more: bool| {
        far(
            200,
            &json!({ "data": [{ "id": id, "description": marker }], "has_more": more }),
        )
    };
    let marker = speech_hosted::act_marker(&act);
    let (first, found) = (page("a", "other", true), page("b", &marker, false));
    let still_more = page("b", "other", true);
    let made = far(200, &json!({ "id": "b" }));
    let gone = far(200, &json!({}));
    let look = encode(&look);
    for (entry, part, args, fars) in [
        ("clone_make", names::CLONE_MAKE, encode(&make), vec![made]),
        (
            "clone_look",
            names::CLONE_LOOK,
            look.clone(),
            vec![first.clone(), found],
        ),
        // no page past the setting's count
        (
            "clone_look",
            names::CLONE_LOOK,
            look,
            vec![first, still_more],
        ),
        (
            "clone_delete",
            names::CLONE_DELETE,
            encode(&delete),
            vec![gone],
        ),
    ] {
        let (plan, values) = window(wire.clone_entry(entry), part.clone(), &[args.clone()]);
        sent(wire, &without(&plan, &[]), &values, &fars);
        let (plan, values) = window(wire.clone_entry(entry), part, &[args.clone(), args]);
        assert_eq!(
            body(wire).window_request(&cx(100), &without(&plan, &[]), &values, &[]),
            None
        );
    }
}

/// With no bound of pages set a look is planned page after page; a cursor the list already gave ends the plan, as it
/// ends the body's own look.
#[test]
fn a_look_with_no_bound_set_is_planned_page_after_page_until_the_list_goes_round() {
    let wire = Wire::SpeechHosted;
    let look = CloneLook {
        act: id("the make"),
        provider: Name::new("provider"),
        route: route("cartesia.speech", "api.cartesia.ai"),
    };
    let entry = wire.clone_entry("clone_look");
    let (plan, values) = window(entry, names::CLONE_LOOK, &[encode(&look)]);
    let nothing_set = call_of_a_person(Place::whole_world(id("world")), 100, Default::default());
    let next = |read: &[FarAnswer]| {
        body(wire).window_request(&nothing_set, &without(&plan, &[]), &values, read)
    };
    let page = |voice: usize| {
        let voice = json!({ "id": format!("voice-{voice}"), "description": "other" });
        far(200, &json!({ "data": [voice], "has_more": true }))
    };
    let mut read: Vec<FarAnswer> = (0..12).map(page).collect();
    assert!(next(&read).is_some(), "a page after the twelfth");
    read.push(page(3));
    assert_eq!(next(&read), None);
}

/// A request that differs in one field is not the planned one; and what the body would refuse is not planned.
#[test]
fn a_changed_request_does_not_match_and_a_call_that_is_not_served_plans_none() {
    let wire = body(Wire::Chat);
    let (plan, values) = planned(Wire::Chat, &chat(), &[vec![text("hello")]]);
    let all = without(&plan, &[]);
    let good = wire.window_request(&cx(100), &all, &values, &[]).unwrap();
    let matches = |sent: &(_, _, _, _)| wire.matches_window_request(&cx(100), &all, &values, &[], sent);
    assert!(matches(&good));
    let changes: [fn(&mut RequestFrame); 6] = [
        |frame| frame.host = "other.example".into(),
        |frame| frame.path.push('x'),
        |frame| frame.query.push(("k".into(), "v".into())),
        |frame| frame.headers.push(("x-more".into(), "1".into())),
        |frame| frame.body.push(b' '),
        |frame| frame.login = None,
    ];
    for (n, change) in changes.iter().enumerate() {
        let mut frame = RequestFrame::read(&good.1).unwrap();
        change(&mut frame);
        let mut changed = good.clone();
        changed.1 = frame.encode();
        assert!(!matches(&changed), "change {n}");
    }
    let mut later = good.clone();
    later.0.until = None;
    assert!(!matches(&later));

    assert_eq!(wire.window_request(&cx(500), &all, &values, &[]), None, "past its deadline");
    let elsewhere = slot(CallKind::Generate, "openai.chat", "undeclared.example");
    let other_vendor = slot(CallKind::Speak, "cartesia.speech", "api.openai.com");
    for (of, base) in [(Wire::Chat, elsewhere), (Wire::SpeechHosted, other_vendor)] {
        let (plan, values) = planned(of, &base, &[vec![text("hello")]]);
        assert_eq!(body(of).window_request(&cx(100), &without(&plan, &[]), &values, &[]), None);
    }
}

/// What the kept groups join to. A message with no part is dropped by the chat wire, and refused where it is a whole
/// group; a tool's call and its result stay in one group.
#[test]
fn chat_drops_empty_wrapper_and_keeps_selected_text() {
    let joined = |wire: Wire, base: &SlotRequest, runs: &[Vec<Message>], withheld: &[usize]| {
        let (plan, values) = planned(wire, base, runs);
        let body = body(wire);
        let args = body
            .window_codec()
            .unwrap()
            .project(&without(&plan, withheld), &values)?;
        Some(decode::<SlotRequest>(&args).messages)
    };
    let empty = |role| message(role, Vec::new());
    let pair = vec![tool_call(), tool_result()];
    let run = vec![empty(Role::System), text("kept"), empty(Role::Tool)];
    let wrapped = [run, pair.clone(), vec![text(SECRET)]];
    assert_eq!(
        joined(Wire::Chat, &chat(), &wrapped, &[2]),
        Some(vec![text("kept"), tool_call(), tool_result()])
    );
    let embed = slot(CallKind::Embed, "openai.embed", "api.openai.com");
    let empty_first = [vec![empty(Role::User)], vec![text("kept")]];
    let apart = [vec![tool_call()], vec![tool_result()]];
    let half_empty = [vec![empty(Role::User), text("kept")]];
    let result_alone = [vec![text("kept")], vec![tool_result()]];
    for (wire, base, runs, withheld) in [
        (Wire::Chat, chat(), &empty_first[..], &[1][..]),
        (Wire::Chat, chat(), &empty_first, &[]),
        (Wire::Chat, chat(), &apart, &[]),
        (Wire::Chat, chat(), &apart, &[0]),
        (Wire::Chat, chat(), &[pair.clone(), pair], &[]),
        (Wire::Embed, embed.clone(), &half_empty, &[]),
        (Wire::Embed, embed, &result_alone, &[1]),
    ] {
        assert_eq!(joined(wire, &base, runs, withheld), None, "{runs:?}");
    }
}

/// A send the Gate refused left nothing, and another offer may take the call; of one whose end nobody can tell, none may.
#[test]
fn a_refused_send_says_whether_anything_may_have_left() {
    let body = body(Wire::Chat);
    let request = SlotRequest {
        messages: vec![text("a question")],
        ..chat()
    };
    for (word, class) in [
        ("gate.no_room", FailureClass::NotSent),
        ("gate.send_not_confirmed", FailureClass::CutAfterSend),
    ] {
        let refusal = PortAnswer::Refused(Refusal::new(Name::new(word), "refused"));
        let alone = BodyAlone::new(&body, cx(100), Rows::default(), [refusal]);
        let answer = alone.call(&Wire::Chat.serve(), encode(&request)).unwrap();
        let SlotAnswer::Failed(failure) = decode(&answer.output) else {
            panic!("{word}")
        };
        assert_eq!((failure.class, failure.detail.as_str()), (class, word));
    }
}
