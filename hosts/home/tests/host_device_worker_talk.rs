//! A role whose offer is a model the device worker holds, called through the Gate. The worker is played back from the
//! recorded wire (`WIRE_DIR`: the twelve files of WIRE-LOCKED.md, section j) behind the host's real supervisor, so a
//! request is read where the worker heard it and an answer where its caller gets it: no model and no GPU. Without
//! `WIRE_DIR` only the streams a test makes itself are played.
#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

use core_gate::types::Receipt;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use host_node::local_models::{
    DeviceHandle, InputEncoding, LocalInferenceBody, LocalModelRuntime, PoolSettings,
    VerifiedRuntime,
};
use pack_local_inference::leans_on::CODEC_LOCAL;
use pack_local_inference::organ_entry::TextFinish;
use pack_local_inference::slot_failure::{DEADLINE, DONE_WITHOUT_MESSAGE, STREAM_OP, STREAM_SEQ};
use pack_model_routing::forms::{
    AttemptAnswered, AttemptAsked, Bind, CacheWindows, CallAnswered, CallAsked, CallKind,
    FailureClass, Finish, Locality, Message, Model, Offer, PaidBy, Part, PassedOver, Prices,
    Provider, Role, RowsChanged, Season, SlotAnswer, Unable,
};
use pack_model_routing::verbs;
use proofs_host::kit::sha256;
use proofs_host::models::id;
use proofs_host::models::recorded_worker::{Exchange, RecordedWorker};
use proofs_host::program::wait_for;
use proofs_host::{Build, Vault};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The build the wire was recorded from.
const LOCKED_SHA256: &str = "f2f1174d3c3cc8cba8bef2d6a0f0617c6bb0c02d97e4e41ba8d70db27757276d";
const LOCKED_BYTES: u64 = 2_000_312;

const HELLO: &str = "wire_01_hello_no_budget";
const TEXT_TALK: &str = "wire_05_generate_text_json_streamed";
/// What file 05 answers.
const TEXT_ANSWER: &str = " over water.\n月夜猫。\n";

fn path_in(variable: &str) -> Option<PathBuf> {
    let path = std::env::var_os(variable).filter(|path| !path.is_empty());
    path.map(PathBuf::from)
}

fn recorded(wire: &Path, name: &str) -> Exchange {
    Exchange::read(&wire.join(format!("{name}.json")))
}

/// The model a request names, as the runtime is told of it.
fn held(talk: &Exchange) -> DeviceHandle {
    let body = &talk.request["body"];
    let encoding = match body["input"]["encoding"].as_str() {
        Some("text_json") => InputEncoding::TextJson,
        _ => InputEncoding::ChatJson,
    };
    DeviceHandle {
        handle: body["model"].as_str().expect("a handle").into(),
        encoding,
    }
}

fn place() -> Place {
    Place::whole_world(id("a home"))
}

fn put(vault: &mut Vault, verb: Name, row: &impl Serialize) {
    let _: RowsChanged = vault.owner(verb, row, place());
}

/// A vault whose local models are `runtime`'s. The model of each talk is the one offer of a role of its name, and the
/// role `any` has them all in this order.
fn home(runtime: &Arc<LocalModelRuntime>, talks: &[&Exchange]) -> Vault {
    let routing = pack_model_routing::declaration();
    let local = pack_local_inference::declaration();
    let entry = LocalInferenceBody::new(Some(runtime.clone()));
    let build = Build::default()
        .with_pack(routing.clone(), pack_model_routing::body())
        .with_pack(local.clone(), entry);
    let mut vault = Vault::open(build);
    vault.install(&routing);
    vault.install(&local);
    let provider = Provider {
        name: "this-machine".into(),
        filler: Name::new("local"),
        locality: Locality::OnDevice,
        host: None,
        base_path: String::new(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, CODEC_LOCAL.into())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: true,
        max_output_tokens: 0,
    };
    put(&mut vault, verbs::PROVIDER_PUT, &provider);
    let names: Vec<String> = talks.iter().map(|talk| held(talk).handle).collect();
    let mut roles = BTreeMap::from([("any".to_string(), names.clone())]);
    for name in names {
        let model = Model {
            id: format!("local/{name}"),
            kinds: vec![CallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: 2048,
            max_output_tokens: 256,
            prices: Prices::default(),
            descriptions: ["a local model", "", "", ""].map(String::from),
            scores: Vec::new(),
            retires_at: None,
            abilities: Vec::new(),
        };
        let offer = Offer {
            name: name.clone(),
            model: model.id.clone(),
            provider: provider.name.clone(),
            wire_model: name.clone(),
            kinds: vec![CallKind::Generate],
            paid: PaidBy::Free,
        };
        put(&mut vault, verbs::MODEL_PUT, &model);
        put(&mut vault, verbs::OFFER_PUT, &offer);
        roles.insert(name.clone(), vec![name]);
    }
    let season = Season {
        name: "latest".into(),
        roles,
        replaced: None,
    };
    put(&mut vault, verbs::SEASON_PUT, &season);
    put(&mut vault, verbs::HERE_REPORT, &());
    vault
}

/// The call that asks a recorded request again: its input and its parameters, for the role of its model.
fn ask(talk: &Exchange) -> CallAsked {
    let input = &talk.file["payload_json"];
    let text = input["text"].as_str();
    let text = text.or_else(|| input["messages"][0]["content"].as_str());
    let params = talk.request["body"]["params"].as_object();
    let params = params.expect("its parameters").iter();
    CallAsked {
        bind: Bind::Role(held(talk).handle),
        messages: vec![Message {
            role: Role::User,
            parts: vec![said(text.expect("its input"))],
        }],
        tools: Vec::new(),
        params: params
            .map(|(name, value)| (name.clone(), value.to_string()))
            .collect(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    }
}

fn said(text: &str) -> Part {
    Part::Text {
        text: text.into(),
        signature: None,
    }
}

/// How one attempt at the offer of `talk`'s model fails.
fn failure(vault: &mut Vault, talk: &Exchange, call: CallAsked) -> (FailureClass, String) {
    let asked = AttemptAsked {
        offer: held(talk).handle,
        kind: CallKind::Generate,
        call,
        ends_when_held: false,
    };
    let answered: AttemptAnswered = vault.owner(verbs::ATTEMPT_FREE, &asked, place());
    match answered.answer {
        SlotAnswer::Failed(failure) => (failure.class, failure.detail),
        served => panic!("the call is not served: {served:?}"),
    }
}

/// A request without the ids that each host and each start of a worker give out anew.
fn without_its_ids(mut request: Value) -> Value {
    for id in ["/request_id", "/epoch", "/body/input/buffer_id"] {
        request.pointer_mut(id).expect("the id").take();
    }
    request
}

/// Files 05, 06 and 10, kept and unkept: the request is the recorded one, the answer is the final's content to the
/// byte (its U+FFFD too, and the character that came as three tokens), and the receipts say its usage, its finish and
/// which model made it.
#[test]
fn a_recorded_talk_is_answered_by_its_finals_content_and_receipted_by_its_worker() {
    let Some(wire) = path_in("WIRE_DIR") else {
        return;
    };
    let talks = [
        TEXT_TALK,
        "wire_06_generate_chat_json_streamed",
        "wire_10_generate_chat_json_utf8_split_streamed",
    ];
    let talks = talks.map(|name| recorded(&wire, name));
    let texts = [TEXT_ANSWER, "\u{FFFD}\\O\u{FFFD} \u{FFFD}", "月\n"];
    let verbs = [verbs::GENERATE, verbs::GENERATE_UNKEPT, verbs::GENERATE];
    let worker = RecordedWorker::new(&recorded(&wire, HELLO), &talks.each_ref());
    let runtime = worker.runtime(talks.iter().map(held).collect());
    let mut vault = home(&runtime, &talks.each_ref());
    let mut made_by = BTreeSet::new();
    for ((talk, verb), text) in talks.iter().zip(verbs).zip(texts) {
        let answered: CallAnswered = vault.owner(verb, &ask(talk), place());
        assert_eq!(answered.parts, [said(text)]);
        let last: Value = serde_json::from_str(talk.said.last().unwrap()).unwrap();
        let (last, usage) = (&last["body"], &last["body"]["usage"]);
        assert_eq!(last["message"]["content"], text);
        let receipt = runtime.stats().device.last_receipt.expect("its receipt");
        let finishes = match last["finish_reason"].as_str() {
            Some("stop") => (Finish::Stop, TextFinish::Stop),
            _ => (Finish::Length, TextFinish::Length),
        };
        assert_eq!((answered.finish, receipt.finish), finishes);
        let counts = [receipt.prompt_tokens, receipt.completion_tokens];
        let recorded = json!([usage["prompt_tokens"], usage["completion_tokens"]]);
        assert_eq!(json!(counts), recorded);
        let told = answered.usage.expect("its usage");
        assert_eq!([told.input.total, told.output.total], counts);
        let identity = &usage["inference_calls"][0]["worker"];
        assert_eq!(&receipt.worker, identity);
        let model = identity["identity"]["model"].as_str().expect("its pin");
        made_by.insert(format!("{}@{model}", held(talk).handle));
    }
    let heard = worker.heard();
    assert_eq!((heard.len(), runtime.stats().device.starts), (3, 1));
    for ((request, input), talk) in heard.into_iter().zip(&talks) {
        let recorded = without_its_ids(talk.request.clone());
        assert_eq!(without_its_ids(request), recorded);
        assert_eq!(talk.file["sha256"], sha256(input.as_bytes()));
    }
    // The Gate's receipt of each fill names the model by the hash of its file.
    let rows = vault.stored_rows().into_iter().map(|(_, row)| row);
    let receipts = rows.filter(|row| row.kind.as_str() == "gate.receipt");
    let receipts = receipts.map(|row| row.read_in_form::<Receipt>().expect("a receipt"));
    let fills = receipts.filter(|r| r.verb == pack_local_inference::verbs::SLOT_SERVE);
    let named = fills.filter_map(|receipt| Some(receipt.made_with?.model));
    assert_eq!(named.collect::<BTreeSet<_>>(), made_by);
}

/// File 07, ended by the caller and by a spent deadline: the cancel names the request on the socket that asked it, the
/// worker's `cancel_ack` and `released` end the call, nothing it said is kept, and the same worker is asked again.
#[test]
fn a_cancelled_talk_is_released_on_its_socket_and_keeps_no_text() {
    let Some(wire) = path_in("WIRE_DIR") else {
        return;
    };
    let talk = recorded(&wire, "wire_07_generate_chat_json_streamed_cancelled");
    let worker = RecordedWorker::new(&recorded(&wire, HELLO), &[&talk, &talk]);
    let runtime = worker.runtime(vec![held(&talk)]);
    let mut vault = home(&runtime, &[&talk]);
    let answered: CallAnswered = std::thread::scope(|scope| {
        scope.spawn(|| {
            let asked = || (!worker.heard().is_empty()).then_some(());
            wait_for("the request at the worker", asked);
            runtime.cancel_talks();
        });
        vault.owner(verbs::GENERATE, &ask(&talk), place())
    });
    let ended = (answered.parts, answered.finish);
    assert_eq!(ended, (vec![], Finish::Cancelled));
    let late = CallAsked {
        deadline: Some(Moment(vault.now() + 500)),
        ..ask(&talk)
    };
    let ended = failure(&mut vault, &talk, late);
    assert_eq!(ended, (FailureClass::Timeout, DEADLINE.into()));
    let (cancel, _) = talk.cancel.expect("the recorded cancel");
    let heard = worker.heard();
    assert_eq!(heard.len(), 4);
    for call in heard.chunks_exact(2) {
        let mut expected = cancel.clone();
        expected["request_id"] = call[0].0["request_id"].clone();
        assert_eq!(call[1].0, expected);
    }
    let stats = runtime.stats().device;
    assert_eq!((stats.starts, stats.last_receipt), (1, None));
}

/// File 03: a handle the worker does not hold is refused, the next offer of the role answers, and it is the same
/// worker that does.
#[test]
fn an_unknown_model_falls_through_to_the_next_offer_of_the_same_worker() {
    let Some(wire) = path_in("WIRE_DIR") else {
        return;
    };
    let refused = recorded(&wire, "wire_03_generate_unloaded_handle_refused");
    let talk = recorded(&wire, TEXT_TALK);
    let worker = RecordedWorker::new(&recorded(&wire, HELLO), &[&refused, &talk]);
    let runtime = worker.runtime(vec![held(&refused), held(&talk)]);
    let mut vault = home(&runtime, &[&refused, &talk]);
    let call = CallAsked {
        bind: Bind::Role("any".into()),
        ..ask(&talk)
    };
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &call, place());
    assert_eq!(answered.parts, [said(TEXT_ANSWER)]);
    let passed = PassedOver {
        offer: held(&refused).handle,
        why: Unable::Failed(FailureClass::NotSent),
    };
    assert_eq!(answered.served.passed_over, [passed]);
    let heard = worker.heard();
    let asked = heard.iter().map(|(request, _)| &request["body"]["model"]);
    let handles = [&refused, &talk].map(|talk| held(talk).handle);
    assert!(asked.eq(&handles));
    assert_eq!(runtime.stats().device.starts, 1);
}

/// A stream that is right but for one thing ends as a failure of the closed list that says what it was. The tokens it
/// gave are no answer.
#[test]
fn a_stream_that_is_not_exact_or_ends_without_its_message_is_a_named_failure() {
    let frame = |seq: usize, op: &str, body: Value| {
        json!({
            "v": 1, "op": op, "request_id": 1, "epoch": "e", "body": body, "seq": seq,
        })
    };
    let done = json!({
        "outcome": "done", "model": "made", "finish_reason": "stop",
        "usage": {
            "prompt_tokens": 1, "completion_tokens": 2, "inference_calls": [{ "worker": {} }],
        },
    });
    let right = vec![
        frame(0, "accepted", json!({})),
        frame(1, "admitted", json!({})),
        frame(2, "first_token", json!({})),
        frame(3, "token", json!({ "text": "a part " })),
        frame(4, "token", json!({ "text": "of an answer" })),
        frame(5, "final", done),
    ];
    let (mut gap, mut repeat, mut unknown) = (right.clone(), right.clone(), right.clone());
    gap.remove(3);
    repeat.insert(3, right[3].clone());
    unknown[3]["op"] = json!("tool_call");
    let says = |frames: &[Value]| Exchange {
        request: json!({ "body": { "model": "made", "params": { "max_tokens": 8 } } }),
        file: json!({ "payload_json": { "text": "hi" } }),
        said: frames.iter().map(Value::to_string).collect(),
        cancel: None,
    };
    let hello = says(&[frame(0, "hello", json!({ "mode": "device" }))]);
    for (frames, detail) in [
        (right, DONE_WITHOUT_MESSAGE),
        (gap, STREAM_SEQ),
        (repeat, STREAM_SEQ),
        (unknown, STREAM_OP),
    ] {
        let talk = says(&frames);
        let worker = RecordedWorker::new(&hello, &[&talk]);
        let mut vault = home(&worker.runtime(vec![held(&talk)]), &[&talk]);
        let ended = failure(&mut vault, &talk, ask(&talk));
        assert_eq!(ended, (FailureClass::ServerError, detail.into()));
    }
}

/// The locked build itself, on a machine that has it (`NEON_DEVICE_WORKER`): its bytes are the ones the wire was
/// recorded from, and with the specimen (`KEEPSAKE_GGUF`) it loads the model by the recorded request and answers
/// file 05's input. Where they are not set there is nothing to check.
#[test]
fn the_locked_build_itself_answers_about_a_model_it_loaded() {
    let Some(program) = path_in("NEON_DEVICE_WORKER") else {
        return;
    };
    let wire = path_in("WIRE_DIR").expect("WIRE_DIR has the recorded load");
    let loads = fs::read(wire.join("wire_04_load_two_handles_and_list.json")).unwrap();
    let loads: Value = serde_json::from_slice(&loads).unwrap();
    let load = Exchange::of(&loads["load_keepsake_moon"]).request["body"].clone();
    let pins = load["pins"].clone();
    let mut release = pins.clone();
    release["sha256"] = json!(LOCKED_SHA256);
    release["bytes"] = json!(LOCKED_BYTES);
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("release.json");
    fs::write(&record, release.to_string()).unwrap();
    let build = VerifiedRuntime::load(&program, &record).expect("the locked build");
    let Some(specimen) = path_in("KEEPSAKE_GGUF") else {
        return;
    };
    let specimen = fs::read(specimen).expect("the specimen");
    let talk = recorded(&wire, TEXT_TALK);
    let runtime = LocalModelRuntime::native(build, Vec::new(), PoolSettings::default());
    let runtime = Arc::new(runtime.with_device(
        vec![held(&talk)],
        Box::new(move |worker| {
            let loaded = worker.ask("model.load", load.clone(), Some(&specimen));
            loaded.map(drop)
        }),
    ));
    let mut vault = home(&runtime, &[&talk]);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &ask(&talk), place());
    assert!(matches!(&answered.parts[..], [Part::Text { .. }]));
    let receipt = runtime.stats().device.last_receipt.expect("its receipt");
    assert_eq!(receipt.prompt_tokens, 5);
    let identity = &receipt.worker["identity"];
    assert_eq!(identity["kernel_sha256"], pins["kernel_sha256"]);
    assert_eq!(identity["model"], pins["model"]);
}
