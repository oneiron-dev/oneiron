use super::{cartesia_route, far, slot, words};
use crate::body::StepFrame;
use crate::forms::{
    CallKind, CloneDelete, CloneTold, FailureClass, ImageContent, Message, Part, Role, SlotAnswer,
    SlotRequest, SlotRequestOnRoute, ToldOf, names,
};
use crate::requests::hosts::{COHERE, GEMINI, OPENAI, OPENROUTER};
use crate::{Wire, body, keys};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::leave::Input;
use core_pack_api::outside::named::Frame;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::Want;
use core_pack_api::{
    FarAnswer, HeldAct, OutcomeTold, OutsideOutcome, PortAnswer, RequestFrame, RequestKey,
};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp, window, without};
use proofs_host::{decode, frame};
use serde_json::{Value as Json, json};

fn text(text: &str) -> Part {
    Part::Text {
        text: text.into(),
        signature: None,
    }
}

#[test]
fn six_provider_wires_return_awaited_slot_answers_without_not_at_hand() {
    let png = "iVBORw0KGgo=";
    let image = Part::Image {
        media_type: "image/png".into(),
        image: ImageContent::Base64 { data: png.into() },
    };
    let generated = json!({"data":[{"b64_json":png}]});
    let gemini = |part: Json| {
        json!({"candidates":[{
            "content":{"role":"model","parts":[part]}, "finishReason":"STOP"
        }]})
    };
    let mut rank = slot(
        CallKind::Rerank,
        "cohere.rerank",
        COHERE,
        "/v2",
        vec![words()],
    );
    rank.messages.push(Message {
        role: Role::User,
        parts: vec![text("first")],
    });
    let speech = Part::Audio {
        media_type: "audio/wav".into(),
        data: "UklGRg==".into(),
    };
    for (wire, request, json, expected) in [
        (
            Wire::Gemini,
            slot(
                CallKind::Generate,
                "gemini.generate",
                GEMINI,
                "/v1beta",
                vec![words()],
            ),
            gemini(json!({"text":"hi"})),
            text("hi"),
        ),
        (
            Wire::Rerank,
            rank,
            json!({"results":[{"index":0,"relevance_score":0.5}]}),
            Part::Score {
                index: 0,
                score: 0.5,
            },
        ),
        (
            Wire::SpeechHosted,
            slot(
                CallKind::Transcribe,
                "openai.transcribe",
                OPENAI,
                "/v1",
                vec![speech],
            ),
            json!({"text":"heard"}),
            text("heard"),
        ),
        (
            Wire::ImageOpenai,
            slot(
                CallKind::Image,
                "openai.image",
                OPENAI,
                "/v1",
                vec![words()],
            ),
            generated.clone(),
            image.clone(),
        ),
        (
            Wire::ImageGemini,
            slot(
                CallKind::Image,
                "gemini.image",
                GEMINI,
                "/v1beta",
                vec![words()],
            ),
            gemini(json!({"inlineData":{"mimeType":"image/png","data":png}})),
            image.clone(),
        ),
        (
            Wire::ImageOpenrouter,
            slot(
                CallKind::Image,
                "openrouter.image",
                OPENROUTER,
                "/api/v1",
                vec![words()],
            ),
            generated,
            image,
        ),
    ] {
        let filler = body(wire);
        let cx = call_of_a_person(Place::whole_world(id("home")), 1, Default::default());
        let held = HeldAct(id("send"));
        let answers = [PortAnswer::Held(held), far(200, json)];
        let core = BodyAlone::new(&filler, cx, Rows::default(), answers);
        let serve = || core.call(&wire.serve(), encode(&request)).unwrap();
        assert_eq!(serve().waits_on, Some(held));
        let answer: SlotAnswer = decode(&serve().output);
        let SlotAnswer::Served { parts, .. } = answer else {
            panic!("{wire:?}: {answer:?}")
        };
        assert_eq!(parts, [expected], "{wire:?}");
        let [first, resumed]: [_; 2] = core.ports.take().try_into().unwrap();
        assert_eq!(first.0.operation, wire.name("provider.send"));
        assert_eq!(first.1, resumed.1);
    }
}

#[test]
fn embed_batch_responses_chain_and_clone_end_fail_closed() {
    let home = Place::whole_world(id("home"));
    let wire = Wire::Embed;
    let filler = body(wire);
    let route_name = "model.route.near";
    let endpoint = Value::Map(
        [
            ("url".into(), Value::Text("https://near.example/v1".into())),
            ("transport".into(), Value::Text("json".into())),
        ]
        .into(),
    );
    let servers = Value::Map([(route_name.into(), endpoint)].into());
    let cx = call_of_a_person(home, 1, [(wire.name("servers"), servers)].into());
    let data = json!({"data":[
        {"index":2,"embedding":[3]}, {"index":0,"embedding":[1]}, {"index":1,"embedding":[2]}
    ]});
    for named in [false, true] {
        let host = if named { "near.example" } else { OPENAI };
        let docs = vec![text("zero"), text("one"), text("two")];
        let mut request = slot(CallKind::Embed, "openai.embed", host, "/v1", docs);
        request.route.login = None;
        let args = if named {
            encode(&SlotRequestOnRoute {
                request,
                route_name: route_name.into(),
            })
        } else {
            encode(&request)
        };
        let short = json!({"data":[{"index":0,"embedding":[1]}]});
        let answers = [far(200, data.clone()), far(200, short)];
        let core = BodyAlone::new(&filler, cx.clone(), Rows::default(), answers);
        let serve =
            || -> SlotAnswer { decode(&core.call(&wire.serve(), args.clone()).unwrap().output) };
        let SlotAnswer::Served { parts, .. } = serve() else {
            panic!("batch not served")
        };
        assert_eq!(
            parts,
            [1., 2., 3.].map(|n| Part::Vector { values: vec![n] })
        );
        let [(_, bytes, _)]: [_; 1] = core.ports.take().try_into().unwrap();
        let frame = if named {
            let selected = Frame::read(&bytes).unwrap();
            assert_eq!(selected.name, route_name);
            selected.request
        } else {
            RequestFrame::read(&bytes).unwrap()
        };
        let body: Json = serde_json::from_slice(&frame.body).unwrap();
        assert_eq!(body["input"], json!(["zero", "one", "two"]));
        assert!(matches!(serve(), SlotAnswer::Failed(f) if f.class == FailureClass::Empty));
    }

    let wire = Wire::Responses;
    let filler = body(wire);
    let settings = [(keys::RESPONSES_STORE_AT_PROVIDER, Value::Bool(true))].into();
    let cx = call_of_a_person(home, 1, settings);
    let reply = json!({"id":"resp_1", "status":"completed", "output":[
        {"type":"message","content":[{"type":"output_text","text":"hello"}]}
    ]});
    let mut request = slot(
        CallKind::Generate,
        "openai.responses",
        OPENAI,
        "/v1",
        vec![words()],
    );
    let answers = [
        far(200, reply.clone()),
        far(200, reply.clone()),
        far(200, reply),
    ];
    let mut core = BodyAlone::new(&filler, cx, Rows::default(), answers);
    let first = core.call(&wire.serve(), encode(&request)).unwrap();
    let [Want::Put(draft)] = first.batch.wants.as_slice() else {
        panic!("no chain")
    };
    let (key, row) = draft.clone().stamped(&stamp("chain"));
    core.rows.0.insert(key, row);
    request.messages.push(Message {
        role: Role::Assistant,
        parts: vec![text("hello")],
    });
    request.messages.push(Message {
        role: Role::User,
        parts: vec![text("again")],
    });
    core.call(&wire.serve(), encode(&request)).unwrap();
    request.messages[0].parts = vec![text("different")];
    core.call(&wire.serve(), encode(&request)).unwrap();
    let sent = core.ports.take();
    let turn = |i: usize| -> Json {
        let frame = RequestFrame::read(&sent[i].1).unwrap();
        serde_json::from_slice(&frame.body).unwrap()
    };
    assert_eq!(turn(1)["previous_response_id"], "resp_1");
    assert_eq!(turn(1)["input"].as_array().unwrap().len(), 1);
    assert!(turn(2).get("previous_response_id").is_none());

    let wire = Wire::SpeechHosted;
    let filler = body(wire);
    let cx = call_of_a_person(home, 1, Default::default());
    let key = RequestKey {
        act: id("send"),
        number: 3,
    };
    let answers = [
        PortAnswer::Journalled(key),
        PortAnswer::Answered(encode(&())),
    ];
    let mut core = BodyAlone::new(&filler, cx, Rows::default(), answers);
    let delete = CloneDelete {
        provider: Name::new("cartesia"),
        route: cartesia_route(),
        provider_voice_id: "voice".into(),
        act: id("drop"),
    };
    let sent = core
        .call(&wire.name("clone_delete"), encode(&delete))
        .unwrap();
    let [Want::Put(draft)] = sent.batch.wants.as_slice() else {
        panic!("no send row")
    };
    let (sent_key, row) = draft.clone().stamped(&stamp("sent"));
    core.rows.0.insert(sent_key.clone(), row);
    core.ports.take();
    let end = |outcome| {
        let told = OutcomeTold {
            act: key.act,
            request: key.number,
            port: wire.provider_port(),
            outcome,
        };
        core.call(&wire.clone_end_entry("clone_delete"), encode(&told))
            .unwrap()
    };
    assert!(end(OutsideOutcome::NotConfirmed).batch.wants.is_empty());
    assert!(core.ports.borrow().is_empty());
    let word = Name::new("gate.request_not_declared");
    let failed = end(OutsideOutcome::Failed { word: word.clone() });
    let [(call, bytes, _)]: [_; 1] = core.ports.take().try_into().unwrap();
    assert_eq!(call.operation, crate::ports::CLONE_TOLD);
    let told: CloneTold = decode(&bytes);
    assert_eq!((told.act, told.what), (delete.act, ToldOf::Deleted));
    assert!(!told.done);
    assert_eq!(told.word, word.as_str());
    assert_eq!(failed.batch.wants, [Want::Delete(sent_key)]);
}

#[test]
fn system_one_sends_a_bound_tag_pack_with_its_budget_and_limits_the_answer() {
    let wire = Wire::SystemOne;
    let filler = body(wire);
    let settings = [
        (keys::SYSTEM_ONE_RESPONSE_MAX_BYTES, Value::Int(64)),
        (keys::SYSTEM_ONE_IMAGE_EDGE_MAX, Value::Int(1)),
    ]
    .into();
    let cx = call_of_a_person(Place::whole_world(id("home")), 10, settings);
    let answers = [
        far(200, json!({"answers":{"q0":true}})),
        far(200, json!({"answers":"x".repeat(100)})),
    ];
    let core = BodyAlone::new(&filler, cx, Rows::default(), answers);
    let question = json!({"text":"Is it?", "contract":{"kind":"noul"}});
    let tag = json!({"questions":[{"question":question}], "state":{}});
    let mut request = slot(
        CallKind::Tag,
        "system_one.pack",
        "mine.example",
        "",
        vec![text(&tag.to_string())],
    );
    request.deadline = Some(Moment(110));
    let serve = |r: &crate::forms::SlotRequest| -> SlotAnswer {
        decode(&core.call(&wire.serve(), encode(r)).unwrap().output)
    };
    let SlotAnswer::Served { parts, .. } = serve(&request) else {
        panic!("no tag answer")
    };
    assert_eq!(parts, [text(r#"{"answers":{"q0":true}}"#)]);
    let frame = RequestFrame::read(&core.ports.borrow()[0].1).unwrap();
    let sent: Json = serde_json::from_slice(&frame.body).unwrap();
    assert_eq!(frame.path, "/systemone");
    assert_eq!(sent["budget_ms"], 100);
    assert_eq!(sent["questions"]["q0"]["instructions"], "Is it?");
    assert!(matches!(serve(&request), SlotAnswer::Failed(f) if f.class == FailureClass::Empty));
    let mut oversized = tag;
    oversized["images"] = json!([["image/png", "iVBORw0KGgoAAAANSUhEUgAAAAIAAAAB"]]);
    request.messages[0].parts = vec![text(&oversized.to_string())];
    assert!(
        matches!(serve(&request), SlotAnswer::Failed(f) if f.class == FailureClass::InvalidRequest)
    );
    request.route.login = None;
    assert!(
        matches!(serve(&request), SlotAnswer::Failed(f) if f.class == FailureClass::RouteRefused)
    );
}

fn comfyui_request() -> SlotRequest {
    let workflow = json!({
        "graph":{"6":{"inputs":{"text":"", "width":0, "height":0, "image":""}}, "9":{"inputs":{}}},
        "references":[{"node":"6","input":"image"}],
        "prompt":{"node":"6","input":"text"}, "width":{"node":"6","input":"width"},
        "height":{"node":"6","input":"height"}, "output_node":"9"
    });
    let mut request = slot(
        CallKind::Image,
        "comfyui.image",
        "mine.example",
        "",
        vec![
            text("a tree"),
            Part::Image {
                media_type: "image/png".into(),
                image: ImageContent::Base64 {
                    data: "iVBORw0KGgo=".into(),
                },
            },
        ],
    );
    request
        .provider_options
        .insert(request.route.provider.clone(), workflow.to_string());
    request.params.insert("width".into(), "768".into());
    request
}

#[test]
fn comfyui_submits_the_filled_workflow_and_polls_only_the_returned_job_within_bounds() {
    let wire = Wire::ImageComfyui;
    let filler = body(wire);
    let settings = [
        (keys::COMFYUI_POLLS_MAX, Value::Int(2)),
        (keys::COMFYUI_POLL_EVERY_SECS, Value::Int(0)),
        (keys::COMFYUI_IMAGE_MAX_BYTES, Value::Int(8)),
    ]
    .into();
    let cx = call_of_a_person(Place::whole_world(id("home")), 1, settings);
    let queued = json!({"prompt_id":"job-1"});
    let history = json!({"job-1":{"outputs":{"9":{"images":[{"filename":"result.png"}]}}}});
    let image = FarAnswer {
        status: 200,
        body: b"\x89PNG\r\n\x1a\n".to_vec(),
        ..FarAnswer::default()
    };
    let answers = [
        far(200, json!({"name":"input.png"})),
        far(200, queued.clone()),
        far(200, json!({})),
        far(200, history),
        PortAnswer::Answered(image.encode()),
        far(200, json!({"name":"input.png"})),
        far(200, queued),
        far(200, json!({})),
        far(200, json!({})),
    ];
    let core = BodyAlone::new(&filler, cx, Rows::default(), answers);
    let request = comfyui_request();
    let serve =
        || -> SlotAnswer { decode(&core.call(&wire.serve(), encode(&request)).unwrap().output) };
    let SlotAnswer::Served { parts, .. } = serve() else {
        panic!("no image")
    };
    assert!(
        matches!(parts.as_slice(), [Part::Image { media_type, .. }] if media_type == "image/png")
    );
    let frames: Vec<_> = core
        .ports
        .take()
        .iter()
        .map(|(call, bytes, _)| {
            if call.operation == wire.name("provider.upload") {
                RequestFrame::read(&StepFrame::read(bytes).unwrap().frame).unwrap()
            } else {
                RequestFrame::read(bytes).unwrap()
            }
        })
        .collect();
    let paths: Vec<_> = frames.iter().map(|frame| frame.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/upload/image",
            "/prompt",
            "/history/job-1",
            "/history/job-1",
            "/view"
        ]
    );
    let prompt: Json = serde_json::from_slice(&frames[1].body).unwrap();
    assert_eq!(prompt["prompt"]["6"]["inputs"]["image"], "input.png");
    assert_eq!(prompt["prompt"]["6"]["inputs"]["text"], "a tree");
    assert_eq!(prompt["prompt"]["6"]["inputs"]["width"], 768);
    assert!(matches!(serve(), SlotAnswer::Failed(f) if f.class == FailureClass::Timeout));
    assert_eq!(core.ports.borrow().len(), 4);
}

#[test]
fn intermediate_step_answer_not_at_hand_classifies_as_cut_after_send() {
    let wire = Wire::ImageComfyui;
    let filler = body(wire);
    let request = comfyui_request();
    let cx = call_of_a_person(Place::whole_world(id("home")), 1, Default::default());
    let missing = wire.name(crate::words::ANSWER_NOT_AT_HAND);
    let unconfirmed = Name::new("gate.send_not_confirmed");
    for (word, expected) in [
        (missing, FailureClass::CutAfterSend),
        (unconfirmed, FailureClass::CutAfterSend),
        (Name::new("gate.no_room"), FailureClass::NotSent),
    ] {
        let answers = [PortAnswer::Refused(Refusal::new(word.clone(), "refused"))];
        let core = BodyAlone::new(&filler, cx.clone(), Rows::default(), answers);
        let answer = core.call(&wire.serve(), encode(&request)).unwrap();
        let [(call, ..)]: [_; 1] = core.ports.take().try_into().unwrap();
        assert_eq!(call.operation, wire.name("provider.upload"));
        let SlotAnswer::Failed(failure) = decode(&answer.output) else {
            panic!("expected an upload failure for {word}")
        };
        assert_eq!(failure.class, expected, "{word}");
        assert_eq!(failure.detail, word.as_str());
    }
}

#[test]
fn intermediate_step_classifies_gate_refusals_and_preserves_deadline() {
    let settings = [(keys::RERANK_BATCH_DOCUMENTS, Value::Int(1))].into();
    let cx = call_of_a_person(Place::whole_world(id("home")), 1, settings);
    let mut rank = slot(
        CallKind::Rerank,
        "cohere.rerank",
        COHERE,
        "/v2",
        vec![words()],
    );
    for doc in ["first", "second", "third"] {
        rank.messages.push(Message {
            role: Role::User,
            parts: vec![text(doc)],
        });
    }
    let refusals = [
        ("gate.send_not_confirmed", FailureClass::CutAfterSend),
        ("gate.no_room", FailureClass::NotSent),
    ];
    let refused = |word| PortAnswer::Refused(Refusal::new(Name::new(word), "refused"));

    for (wire, mut request, path) in [
        (Wire::Rerank, rank.clone(), "/v2/rerank"),
        (Wire::ImageComfyui, comfyui_request(), "/upload/image"),
    ] {
        let filler = body(wire);
        for deadline in [None, Some(Moment(110))] {
            request.deadline = deadline;
            for (word, class) in refusals {
                let answers = [refused(word), far(500, json!({}))];
                let core = BodyAlone::new(&filler, cx.clone(), Rows::default(), answers);
                let answer = core.call(&wire.serve(), encode(&request)).unwrap();
                let SlotAnswer::Failed(failure) = decode(&answer.output) else {
                    panic!("{wire:?}: expected a typed refusal for {word}")
                };
                assert_eq!((failure.class, failure.detail.as_str()), (class, word));
                let [(call, bytes, _)]: [_; 1] = core.ports.take().try_into().unwrap();
                assert_eq!(call.filler, Some(wire.pack()));
                assert_eq!(call.until, deadline);

                // Run the fill with just the captured arguments, as the Gate does.
                filler.step(&frame(bytes), &core).unwrap();
                let [(send, outside, _)]: [_; 1] = core.ports.take().try_into().unwrap();
                assert_eq!(send.operation, wire.name("provider.send"));
                assert_eq!(send.filler, None);
                assert_eq!(send.until, deadline);
                assert_eq!(RequestFrame::read(&outside).unwrap().path, path);
            }
        }
    }

    let wire = Wire::Rerank;
    let filler = body(wire);
    rank.deadline = Some(Moment(220));
    let fragments: Vec<_> = rank
        .messages
        .iter()
        .map(|message| {
            encode(&SlotRequest {
                messages: vec![message.clone()],
                ..rank.clone()
            })
        })
        .collect();
    let (mut plan, values) = window(wire.serve(), names::SLOT_REQUEST, &fragments);
    for document in &mut plan.groups[1..] {
        document.dependencies.push(Input::Ingress(0));
    }
    let all = without(&plan, &[]);
    let prior = [FarAnswer {
        status: 200,
        body: br#"{"results":[{"index":0,"relevance_score":0.5}]}"#.to_vec(),
        ..FarAnswer::default()
    }];
    for (word, class) in refusals {
        let answers = [PortAnswer::Answered(prior[0].encode()), refused(word)];
        let core = BodyAlone::new(&filler, cx.clone(), Rows::default(), answers);
        let answer = core.call(&wire.serve(), encode(&rank)).unwrap();
        let SlotAnswer::Served { parts, terminal } = decode(&answer.output) else {
            panic!("expected a partial score for {word}")
        };
        assert_eq!(
            parts,
            [Part::Score {
                index: 0,
                score: 0.5,
            }]
        );
        let failure = terminal.partial.unwrap();
        assert_eq!((failure.class, failure.detail.as_str()), (class, word));
        let sent = core.ports.take();
        assert_eq!(sent.len(), 2);
        for (i, (call, bytes, _)) in sent.into_iter().enumerate() {
            let (planned, payload, ..) = filler
                .window_request(&cx, &all, &values, &prior[..i])
                .unwrap();
            assert_eq!(call.operation, wire.name("provider.batch"));
            assert_eq!(call.until, rank.deadline);
            assert_eq!((planned, payload), (call, bytes));
        }
    }
}
