//! Exercise the real local supervisor and Gate. WIRE_DIR supplies the recorded protocol.
//! The optional locked-build cases additionally require their worker and model files.
#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

use crate::seat_window_support::chat::{chat_call, model, offer, text_part};
use core_gate::types::Receipt;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use host_node::local_models::{
    DeviceHandle, InputEncoding, LocalInferenceBody, LocalModelRuntime, PoolSettings,
    VerifiedRuntime,
};
use pack_local_inference::device_talk::CallReceipt;
use pack_local_inference::leans_on::CODEC_LOCAL;
use pack_local_inference::organ_entry::TextFinish;
use pack_local_inference::slot_failure::{DEADLINE, DONE_WITHOUT_MESSAGE, STREAM_OP, STREAM_SEQ};
use pack_model_routing::forms::{
    AttemptAnswered, AttemptAsked, Bind, CacheWindows, CallAnswered, CallAsked, CallKind,
    FailureClass, Finish, Locality, Model, PaidBy, Part, PassedOver, Provider, RowsChanged, Season,
    SlotAnswer, Unable,
};
use pack_model_routing::verbs;
use proofs_host::kit::sha256;
use proofs_host::models::id;
use proofs_host::models::live_worker::LiveWorker;
use proofs_host::models::recorded_worker::{Exchange, RecordedWorker};
use proofs_host::program::{text, wait_for};
use proofs_host::{Build, Vault};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

const HELLO: &str = "wire_01_hello_no_budget";
const TEXT_TALK: &str = "wire_05_generate_text_json_streamed";
const TEXT_ANSWER: &str = " over water.\n月夜猫。\n";

fn path_in(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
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

fn with_local_provider(runtime: Arc<LocalModelRuntime>) -> (Vault, Provider) {
    let routing = pack_model_routing::declaration();
    let local = pack_local_inference::declaration();
    let entry = LocalInferenceBody::new(Some(runtime));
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
    (vault, provider)
}

/// The role `any` tries the models in wire order.
fn home(runtime: &Arc<LocalModelRuntime>, talks: &[&Exchange]) -> Vault {
    let (mut vault, provider) = with_local_provider(runtime.clone());
    let names: Vec<String> = talks.iter().map(|talk| held(talk).handle).collect();
    let mut roles = BTreeMap::from([("any".to_string(), names.clone())]);
    for name in names {
        let model = Model {
            context_tokens: 2048,
            max_output_tokens: 256,
            ..model(&format!("local/{name}"), "a local model")
        };
        let offer = offer(&name, &model.id, &provider.name, &name, PaidBy::Free).offer();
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
    let text = input["text"]
        .as_str()
        .or_else(|| input["messages"][0]["content"].as_str())
        .expect("input");
    let params = talk.request["body"]["params"].as_object().unwrap();
    CallAsked {
        params: params
            .iter()
            .map(|(name, value)| (name.clone(), value.to_string()))
            .collect(),
        ..chat_call(Bind::Role(held(talk).handle), text)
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

/// Compare the final frame to both the caller's answer and the worker's receipt.
fn recorded_answer(talk: &Exchange, answered: &CallAnswered, receipt: &CallReceipt) -> Value {
    let mut frame: Value = serde_json::from_str(talk.said.last().unwrap()).unwrap();
    let body = frame["body"].take();
    assert_eq!(
        answered.parts,
        [text_part(text(&body["message"]["content"]))]
    );
    let usage = &body["usage"];
    let tokens = [receipt.prompt_tokens, receipt.completion_tokens];
    assert_eq!(
        json!(tokens),
        json!([usage["prompt_tokens"], usage["completion_tokens"]])
    );
    let reported = answered.usage.as_ref().expect("caller usage");
    assert_eq!([reported.input.total, reported.output.total], tokens);
    body
}

fn assert_cancelled(
    vault: &mut Vault,
    runtime: &LocalModelRuntime,
    talk: &Exchange,
    in_flight: impl Fn() -> bool + Send,
) {
    let answer: CallAnswered = std::thread::scope(|scope| {
        scope.spawn(move || {
            wait_for("the request at the worker", || in_flight().then_some(()));
            runtime.cancel_talks();
        });
        vault.owner(verbs::GENERATE, &ask(talk), place())
    });
    assert_eq!((answer.parts, answer.finish), (vec![], Finish::Cancelled));
}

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
        let receipt = runtime.stats().device.last_receipt.expect("its receipt");
        let last = recorded_answer(talk, &answered, &receipt);
        assert_eq!(last["message"]["content"], text);
        let finishes = match last["finish_reason"].as_str() {
            Some("stop") => (Finish::Stop, TextFinish::Stop),
            _ => (Finish::Length, TextFinish::Length),
        };
        assert_eq!((answered.finish, receipt.finish), finishes);
        let identity = &last["usage"]["inference_calls"][0]["worker"];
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
    assert_cancelled(&mut vault, &runtime, &talk, || !worker.heard().is_empty());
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
    assert_eq!(answered.parts, [text_part(TEXT_ANSWER)]);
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

#[test]
fn local_inference_pack_activates_and_reports_ready_through_gate() {
    use pack_local_inference::forms::WeightsStatus;
    use pack_model_routing::forms::Here;

    // Describing a handle needs no worker frames: the pool starts the worker on the first talk.
    let hello = Exchange {
        request: Value::Null,
        file: Value::Null,
        said: Vec::new(),
        cancel: None,
    };
    let worker = RecordedWorker::new(&hello, &[]);
    let model = "made";
    let runtime = worker.runtime(vec![DeviceHandle {
        handle: model.into(),
        encoding: InputEncoding::TextJson,
    }]);
    let (mut vault, _) = with_local_provider(runtime);
    let status: WeightsStatus = vault.owner(pack_local_inference::verbs::STATUS, &(), place());
    assert!(status.rows.is_empty());

    let changed: RowsChanged = vault.owner(verbs::HERE_REPORT, &(), place());
    assert!(changed.put >= 1);
    let (_, row) = vault
        .stored_rows()
        .into_iter()
        .find(|(_, row)| row.kind == pack_model_routing::kinds::HERE)
        .expect("a model.here row");
    let here: Here = row.read_in_form().expect("the local filler report");
    assert_eq!(here.filler, pack_local_inference::PACK);
    assert!(here.models.iter().any(|m| m.model == model && m.ready));
}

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

/// The release supplies the executable pins. The loaded model keeps its own library.
fn released(pins: &mut Value) -> (String, u64) {
    let record = path_in("NEON_RELEASE").expect("NEON_RELEASE has the program's build record");
    let record = fs::read(record).expect("the build record");
    let record: Value = serde_json::from_slice(&record).expect("the build record is JSON");
    let word = |key: &str| text(&record[key]);
    let library = text(&pins["library_version"]);
    pins["runtime"] = word("runtime")
        .replace(word("library_version"), library)
        .into();
    for field in ["features", "kernel_sha256"] {
        pins[field] = word(field).into();
    }
    (
        word("sha256").into(),
        record["bytes"].as_u64().expect("length"),
    )
}

/// Asks one live call, and prints what a proof reports of it (`-- --show-output`): how long its caller waited (for a
/// worker's first call its start and the load are in it), the tokens, and the identity that the receipt gives.
fn observed(
    vault: &mut Vault,
    runtime: &LocalModelRuntime,
    call: &CallAsked,
) -> (CallAnswered, CallReceipt) {
    let asked = Instant::now();
    let answered: CallAnswered = vault.owner(verbs::GENERATE, call, place());
    let wall = asked.elapsed();
    let receipt = runtime.stats().device.last_receipt.expect("its receipt");
    let seen = json!({
        "wall_ms": wall.as_secs_f64() * 1000.0,
        "prompt_tokens": receipt.prompt_tokens,
        "completion_tokens": receipt.completion_tokens,
        "identity": receipt.worker["identity"],
    });
    println!("{seen}");
    (answered, receipt)
}

#[test]
fn the_locked_build_itself_answers_about_a_model_it_loaded() {
    let Some(program) = path_in("NEON_DEVICE_WORKER") else {
        return;
    };
    let wire = path_in("WIRE_DIR").expect("WIRE_DIR has the recorded load");
    let loads = recorded_part(
        &wire,
        "wire_04_load_two_handles_and_list",
        "load_keepsake_moon",
    );
    let mut load = loads.request["body"].clone();
    let (hash, bytes) = released(&mut load["pins"]);
    let pins = load["pins"].clone();
    let release = proofs_host::program::with(&pins, json!({"sha256":hash,"bytes":bytes}));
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
            worker
                .ask("model.load", load.clone(), Some(&specimen))
                .map(drop)
        }),
    ));
    let mut vault = home(&runtime, &[&talk]);
    let (answered, receipt) = observed(&mut vault, &runtime, &ask(&talk));
    assert!(matches!(&answered.parts[..], [Part::Text { .. }]));
    assert_eq!(receipt.prompt_tokens, 5);
    let identity = &receipt.worker["identity"];
    assert_eq!(identity["kernel_sha256"], pins["kernel_sha256"]);
    assert_eq!(identity["model"], pins["model"]);
}

#[test]
fn a_tampered_tree_built_worker_is_refused_against_its_build_record() {
    let build = path_in("NEON_DEVICE_WORKER").zip(path_in("NEON_RELEASE"));
    let Some((program, record)) = build else {
        return;
    };
    let built = fs::read(program).expect("the program");
    let folder = tempfile::tempdir().unwrap();
    let copy = folder.path().join("neon-decode");
    let refusal = |bytes: &[u8]| {
        fs::write(&copy, bytes).unwrap();
        VerifiedRuntime::load(&copy, &record).err()
    };
    assert_eq!(refusal(&built), None);
    let mut flipped = built.clone();
    flipped[built.len() / 2] ^= 0xff;
    let by_hash = refusal(&flipped).expect("a changed byte is refused");
    assert!(by_hash.contains("sha256 mismatch"), "{by_hash}");
    let by_length = refusal(&built[..built.len() - 1]).expect("another length is refused");
    assert!(by_length.contains("executable length"), "{by_length}");
}

fn locked_build(file: &str, load: fn(&Path) -> Exchange) -> Option<(LiveWorker, PathBuf)> {
    let (program, model) = path_in("NEON_DEVICE_WORKER").zip(path_in(file))?;
    let wire = path_in("WIRE_DIR").expect("WIRE_DIR has the recorded load");
    let mut load = load(&wire);
    let (hash, bytes) = released(&mut load.request["body"]["pins"]);
    let worker = LiveWorker::new(&program, &hash, bytes, &load, &model);
    Some((worker, wire))
}

fn recorded_part(wire: &Path, file: &str, name: &str) -> Exchange {
    let parts = fs::read(wire.join(format!("{file}.json"))).expect("the record");
    let parts: Value = serde_json::from_slice(&parts).expect("the record is JSON");
    Exchange::of(&parts[name])
}

fn answers_as_recorded(vault: &mut Vault, worker: &LiveWorker, talk: &Exchange) -> Vec<Part> {
    let mut call = ask(talk);
    let stream = talk.request["body"]["stream"].to_string();
    call.params.insert("stream".into(), stream);
    let (answered, receipt) = observed(vault, &worker.runtime, &call);
    recorded_answer(talk, &answered, &receipt);
    for (name, pin) in worker.pins.as_object().expect("the pins") {
        assert_eq!(&receipt.worker["identity"][name], pin, "{name}");
    }
    answered.parts
}

/// The one worker that answered all of a test's calls unloads its model as the record has it, and keeps nothing of it.
/// The sizes of the machine's own memory are not compared.
fn unloads_as_recorded(worker: &LiveWorker, unload: &Exchange) {
    let left = |answer: &Value| {
        let stats = &answer["stats"];
        let sizes = ["gpu_bytes", "cache_pages", "loaded_models"].map(|size| &stats[size]);
        json!([answer["handle"], answer["unloaded"], sizes])
    };
    let unloaded = worker.ask("model.unload", unload.request["body"].clone());
    let recorded: Value = serde_json::from_str(&unload.said[0]).unwrap();
    assert_eq!(left(&unloaded), left(&recorded["body"]));
    assert_eq!(worker.ask("model.list", json!({}))["models"], json!([]));
    assert_eq!(worker.runtime.stats().device.starts, 1);
}

#[test]
fn the_locked_build_itself_serves_qwen35_tiny_chat_json() {
    let load = |wire: &Path| {
        let file = "wire_04_load_two_handles_and_list";
        recorded_part(wire, file, "load_qwen35_tiny")
    };
    let Some((worker, wire)) = locked_build("QWEN35_TINY_GGUF", load) else {
        return;
    };
    let talk = recorded(&wire, "wire_06_generate_chat_json_streamed");
    let mut vault = home(&worker.runtime, &[&talk]);
    answers_as_recorded(&mut vault, &worker, &talk);
    let long = recorded(&wire, "wire_07_generate_chat_json_streamed_cancelled");
    assert_cancelled(&mut vault, &worker.runtime, &long, || {
        worker.ask("model.list", json!({}))["models"][0]["in_flight"] == 1
    });
    let unload = "wire_08_model_unload_both_and_list";
    let unload = recorded_part(&wire, unload, "unload_qwen35_tiny");
    unloads_as_recorded(&worker, &unload);
}

#[test]
fn the_locked_build_itself_serves_qwen35_utf8_split_streamed_and_non_streamed() {
    let load = |wire: &Path| recorded(wire, "wire_09_load_qwen35_utf8_split");
    let Some((worker, wire)) = locked_build("QWEN35_UTF8_SPLIT_GGUF", load) else {
        return;
    };
    let streamed = recorded(&wire, "wire_10_generate_chat_json_utf8_split_streamed");
    let whole = recorded(&wire, "wire_11_generate_chat_json_utf8_split_non_streamed");
    let mut vault = home(&worker.runtime, &[&streamed]);
    for (talk, streams) in [(&streamed, true), (&whole, false)] {
        assert_eq!(talk.request["body"]["stream"], streams);
        let answer = answers_as_recorded(&mut vault, &worker, talk);
        assert_eq!(answer, [text_part("月\n")]);
    }
    // What a caller says of the stream comes to the worker's call as he said it: a word that does not read ends it there.
    let mut neither = ask(&whole);
    neither.params.insert("stream".into(), "perhaps".into());
    let refused = (FailureClass::InvalidRequest, "local.invalid_stream".into());
    assert_eq!(failure(&mut vault, &whole, neither), refused);
    let unload = recorded(&wire, "wire_12_unload_qwen35_utf8_split");
    unloads_as_recorded(&worker, &unload);
}
