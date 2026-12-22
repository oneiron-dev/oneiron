//! In-memory codec peer for a pinned, text-only launch.

use pack_local_inference::{
    exl3_frame::{
        CHAT_JSON, IncomingFrame, OutgoingFrame, TEXT_JSON, encode_frame, read_frame, text_generate,
    },
    launch_identity::{self, neon},
    runtime_probe::{Readiness, judge_text, qualification_frame, qualification_request},
};
use proptest::prelude::*;
use serde_json::{Value, json};

const EPOCH: &str = "process-1";
const PROBE: u64 = 7;
const USER: &[u8] = br#"{"text":" moon\n<s>"}"#;

fn pins() -> Value {
    let file = format!("blake3:{}", "a".repeat(64));
    let release = json!({
        "executable":"neon-decode", "target":"x86_64-unknown-linux-gnu", "sha256":"b".repeat(64),
        "bytes":1200, "package_sha256":"c".repeat(64), "version":"1.0", "features":"cpu",
        "kernel_sha256":"d".repeat(64), "library_version":"2.0", "runtime":"build-7",
        "backend":"cpu", "opt_level":"3", "specimen_sha256":"e".repeat(64), "official_sample":false
    });
    let mut pins = json!({"model":file, "tokenizer":file, "template":"none"});
    for key in [
        "runtime",
        "features",
        "backend",
        "library_version",
        "kernel_sha256",
    ] {
        pins[key] = release[key].clone();
    }
    pins
}

fn hello(pins: &Value) -> Value {
    let mut identity = pins.clone();
    identity["backend_epoch"] = json!(EPOCH);
    json!({
        "schema":1, "model":pins["model"], "epoch":EPOCH,
        "versions":{"neon-decode":"1.0", "kernel":pins["library_version"]},
        "stats":{"gpu_bytes":0, "cache_pages":0},
        "capabilities":{"input_encodings":["text_json"]},
        "worker":{"kind":"neon-decode", "backend":pins["backend"], "identity":identity, "build_evidence":"unknown"}
    })
}

fn eos(hello: &Value) -> Value {
    json!({
        "v":1, "op":"final", "request_id":PROBE, "epoch":EPOCH, "seq":4,
        "body":{
            "outcome":"done", "model":hello["model"],
            "message":{"role":"assistant", "content":""}, "finish_reason":"stop",
            "usage":{"prompt_tokens":1, "completion_tokens":1, "total_tokens":2, "inference_calls":[{
                "worker":hello["worker"], "output_tokens":1, "end_reason":"stop", "ttft_us":350
            }]}
        }
    })
}

fn framed(payload: &[u8]) -> Vec<u8> {
    let mut bytes = (payload.len() as u64).to_be_bytes().to_vec();
    bytes.extend_from_slice(payload);
    bytes
}

fn read(bytes: &[u8]) -> IncomingFrame {
    let (frame, used) = read_frame(bytes).unwrap().unwrap();
    assert_eq!(used, bytes.len());
    frame
}

fn reply(envelope: &Value) -> IncomingFrame {
    read(&framed(&serde_json::to_vec(envelope).unwrap()))
}

// The peer records only calls that made it onto the wire, including their separate inputs.
fn dispatch(
    hello: &Value,
    pins: &Value,
    verified: bool,
    answer: &Value,
    request: &[u8],
) -> Vec<(IncomingFrame, Vec<u8>)> {
    let mut calls = Vec::new();
    if !neon::hello_agrees(hello, Some(EPOCH), pins, verified) {
        return calls;
    }
    let Some((probe, input)) = qualification_frame(hello, Some(TEXT_JSON), PROBE, 3) else {
        return calls;
    };
    calls.push((read(&encode_frame(&probe).unwrap()), input));
    if judge_text(hello, pins, verified, PROBE, &reply(answer)) == Readiness::Ready
        && let Some((input, body)) =
            text_generate(request, hello["model"].as_str().unwrap(), 4, None)
    {
        let user = OutgoingFrame {
            request_id: PROBE + 1,
            body,
            ..probe
        };
        calls.push((read(&encode_frame(&user).unwrap()), input));
    }
    calls
}

#[test]
fn one_eos_token_unlocks_the_user_call_without_displaying_text() {
    let pins = pins();
    let hello = hello(&pins);
    let answer = eos(&hello);
    let receipt = reply(&answer);
    assert_eq!(receipt.seq, Some(4));
    assert_eq!(
        judge_text(&hello, &pins, true, PROBE, &receipt),
        Readiness::Ready
    );
    let calls = dispatch(&hello, &pins, true, &answer, USER);
    assert_eq!(calls.len(), 2);
    let (probe, input) = &calls[0];
    assert_eq!(probe.seq, None);
    assert_eq!(
        (
            probe.v,
            probe.op.as_str(),
            probe.request_id,
            probe.epoch.as_deref()
        ),
        (1, "generate", PROBE, Some(EPOCH))
    );
    assert_eq!(input, br#"{"text":""}"#);
    assert_eq!(
        probe.body,
        json!({
            "input":{"buffer_id":3,"fd_index":0,"offset":0,"length":11,"encoding":"text_json"},
            "params":{"temperature":0,"max_tokens":1}, "stream":false
        })
    );
    assert_eq!(calls[1].1, USER);
    assert_eq!(calls[1].0.body["params"], json!({}));
    assert_eq!(calls[1].0.body["input"]["length"], USER.len());
    let (_, selected) = qualification_frame(&hello, None, PROBE, 3).unwrap();
    assert_eq!(selected, *input);
}

#[test]
fn only_text_rides_in_the_region_and_scheduling_stays_on_the_body() {
    let schedule = json!({"work_class":"live"});
    let request = r#"{"text":" 月\n<s>","model":"m","temperature":2,"top_k":5,"top_p":1,"max_tokens":12,"seed":35,"return_token_ids":true}"#;
    let (bytes, body) =
        text_generate(request.as_bytes(), "m", 9, schedule.as_object().cloned()).unwrap();
    assert_eq!(bytes, r#"{"text":" 月\n<s>"}"#.as_bytes());
    assert_eq!(
        body,
        json!({
            "input":{"buffer_id":9,"fd_index":0,"offset":0,"length":bytes.len(),"encoding":"text_json"},
            "params":{"model":"m","temperature":2,"top_k":5,"top_p":1,"max_tokens":12,"seed":35,"return_token_ids":true},
            "stream":false, "work_class":"live"
        })
    );
}

proptest! {
    #[test]
    fn region_preserves_the_string_and_counts_bytes(text in any::<String>(), seed in any::<u64>()) {
        let request = serde_json::to_vec(&json!({"text":text,"seed":seed,"min_p":0,"top_k":0})).unwrap();
        let generated = text_generate(&request, "m", 1, None);
        if text.contains('▁') {
            prop_assert!(generated.is_none());
            return Ok(());
        }
        let (bytes, body) = generated.unwrap();
        prop_assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), json!({"text":text}));
        prop_assert_eq!(&body["params"], &json!({"seed":seed,"top_k":0}));
        prop_assert_eq!(&body["input"]["length"], &json!(bytes.len()));
    }
}

#[test]
fn bad_shape_mixed_input_and_invalid_parameters_do_not_dispatch() {
    let pins = pins();
    let hello = hello(&pins);
    for request in [
        r#"{"text":"x","messages":[]}"#,
        r#"{"tools":[],"text":"x"}"#,
    ] {
        assert_eq!(
            dispatch(&hello, &pins, true, &eos(&hello), request.as_bytes()).len(),
            1
        );
    }
    for request in [
        "[]",
        "{}",
        r#"["moon"]"#,
        r#"{"text":1}"#,
        r#"{"text":null}"#,
        r#"{"text":"\u2581"}"#,
        r#"{"text":""}{}"#,
        r#"{"text":"","text":"x"}"#,
        r#"{"text":"","seed":0,"s\u0065ed":1}"#,
        r#"{"text":"","other":0}"#,
        r#"{"text":"","params":{}}"#,
        r#"{"text":"","stream":false}"#,
        r#"{"text":"","n":1}"#,
        r#"{"text":"","min_p":0.01}"#,
        r#"{"text":"","model":"other"}"#,
        r#"{"text":"","temperature":-1}"#,
        r#"{"text":"","temperature":1e999}"#,
        r#"{"text":"","top_k":4294967296}"#,
        r#"{"text":"","top_k":1.2}"#,
        r#"{"text":"","top_p":0}"#,
        r#"{"text":"","top_p":1.1}"#,
        r#"{"text":"","max_tokens":0}"#,
        r#"{"text":"","max_tokens":1.5}"#,
        r#"{"text":"","seed":-1}"#,
        r#"{"text":"","return_token_ids":0}"#,
    ] {
        assert!(
            text_generate(request.as_bytes(), "m", 1, None).is_none(),
            "{request}"
        );
    }
    assert!(text_generate(b"{\"text\":\"\xff\"}", "m", 1, None).is_none());
    let schedule = json!({"n":1});
    assert!(text_generate(USER, "m", 1, schedule.as_object().cloned()).is_none());
}

#[test]
fn chat_uses_the_old_request_and_frame_layout_even_on_the_same_kind() {
    let pins = pins();
    let mut chat = hello(&pins);
    chat["model"] = json!("m");
    chat["capabilities"]["input_encodings"] = json!(["chat_json"]);
    let (probe, input) = qualification_frame(&chat, None, PROBE, 3).unwrap();
    let messages = qualification_request("m")["messages"].clone();
    assert_eq!(
        input,
        serde_json::to_vec(&json!({"messages":messages})).unwrap()
    );
    let body = json!({
        "input":{"buffer_id":3,"fd_index":0,"offset":0,"length":input.len(),"encoding":"chat_json"},
        "params":{"model":"m","temperature":0,"max_tokens":1,"chat_template_kwargs":{"enable_thinking":false}},
        "stream":false
    });
    let payload =
        format!(r#"{{"v":1,"op":"generate","request_id":7,"epoch":"process-1","body":{body}}}"#);
    assert_eq!(encode_frame(&probe).unwrap(), framed(payload.as_bytes()));
    assert!(qualification_frame(&chat, Some(CHAT_JSON), PROBE, 3).is_some());
    assert!(qualification_frame(&chat, Some(TEXT_JSON), PROBE, 3).is_none());
}

#[test]
fn a_text_launch_never_falls_back_or_sends_a_prefix_to_another_encoding() {
    let pins = pins();
    let mut peer = hello(&pins);
    assert!(qualification_frame(&peer, Some(CHAT_JSON), PROBE, 3).is_none());
    assert!(qualification_frame(&peer, Some("other"), PROBE, 3).is_none());
    for capabilities in [
        json!({}),
        json!({"input_encodings":[]}),
        json!({"input_encodings":["other"]}),
        json!({"input_encodings":["chat_json"]}),
        json!({"input_encodings":["text_json","chat_json"]}),
        json!({"input_encodings":["text_json"],"sessions":true}),
    ] {
        peer["capabilities"] = capabilities;
        assert!(qualification_frame(&peer, Some(TEXT_JSON), PROBE, 3).is_none());
        assert!(dispatch(&peer, &pins, true, &eos(&peer), USER).is_empty());
    }
}

fn rejected_launch(hello: &Value, pins: &Value, verified: bool) {
    let answer = eos(hello);
    assert!(!neon::hello_agrees(hello, None, pins, verified));
    assert_ne!(
        judge_text(hello, pins, verified, PROBE, &reply(&answer)),
        Readiness::Ready
    );
    assert!(dispatch(hello, pins, verified, &answer, USER).is_empty());
}

#[test]
fn the_whole_launch_is_pinned_by_value_separately_from_the_process() {
    let pins = pins();
    let peer = hello(&pins);
    assert!(neon::hello_agrees(&peer, None, &pins, true));
    assert!(!neon::hello_agrees(&peer, Some("stale"), &pins, true));
    let mut with_manifest = peer.clone();
    with_manifest["launch_manifest"] = json!("manifest");
    assert!(!launch_identity::hello_agrees(
        &with_manifest,
        None,
        pins["model"].as_str().unwrap(),
        "manifest"
    ));
    rejected_launch(&peer, &pins, false);
    for key in pins.as_object().unwrap().keys() {
        let mut missing = pins.clone();
        missing.as_object_mut().unwrap().remove(key);
        rejected_launch(&hello(&missing), &missing, true);
        let mut changed = peer.clone();
        changed["worker"]["identity"][key] = json!("changed");
        rejected_launch(&changed, &pins, true);
    }
    for (key, value) in [
        ("extra", "pin"),
        ("backend", "gpu"),
        ("runtime", "unknown"),
        ("template", "chat"),
        ("tokenizer", "other"),
    ] {
        let mut bad = pins.clone();
        bad[key] = json!(value);
        rejected_launch(&hello(&bad), &bad, true);
    }
    let mut bad = pins.clone();
    bad["model"] = json!(format!("blake3:{}", "A".repeat(64)));
    bad["tokenizer"] = bad["model"].clone();
    rejected_launch(&hello(&bad), &bad, true);
    let mut bad = pins.clone();
    bad["features"] = json!(["cpu"]);
    rejected_launch(&hello(&bad), &bad, true);
    for (path, value) in [
        ("/worker/identity/features", json!(["cpu"])),
        ("/epoch", json!("")),
        ("/model", json!("other")),
        ("/worker/kind", json!("exl3")),
        ("/worker/backend", json!("gpu")),
        ("/worker/identity/backend_epoch", json!("stale")),
    ] {
        let mut changed = peer.clone();
        *changed.pointer_mut(path).unwrap() = value;
        rejected_launch(&changed, &pins, true);
    }
}

#[test]
fn only_a_successful_final_from_the_probed_incarnation_counts() {
    let pins = pins();
    let hello = hello(&pins);
    let mut answer = eos(&hello);
    answer["body"]["message"]["content"] = json!("m");
    answer["body"]["finish_reason"] = json!("length");
    answer["body"]["usage"]["inference_calls"][0]["end_reason"] = json!("length");
    assert_eq!(
        judge_text(&hello, &pins, true, PROBE, &reply(&answer)),
        Readiness::Ready
    );
    let call = &answer["body"]["usage"]["inference_calls"][0];
    for (path, value) in [
        ("/op", json!("refused")),
        ("/request_id", json!(8)),
        ("/epoch", json!("stale")),
        ("/body/finish_reason", json!("error")),
        ("/body/message/content", Value::Null),
        ("/body/usage/inference_calls", json!([])),
        ("/body/usage/inference_calls", json!([call, call])),
        ("/body/usage/inference_calls/0/output_tokens", json!(0)),
        ("/body/usage/inference_calls/0/output_tokens", json!(2)),
        ("/body/usage/inference_calls/0/end_reason", json!("error")),
        ("/body/usage/inference_calls/0/worker/backend", json!("gpu")),
        (
            "/body/usage/inference_calls/0/worker/identity/backend_epoch",
            json!("stale"),
        ),
        (
            "/body/usage/inference_calls/0/worker/identity/features",
            json!("other"),
        ),
    ] {
        let mut bad = answer.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert_eq!(dispatch(&hello, &pins, true, &bad, USER).len(), 1, "{path}");
    }
    answer["body"]["error"] = json!({"code":"release_failed","message":"release_failed"});
    assert_eq!(dispatch(&hello, &pins, true, &answer, USER).len(), 1);
}

const RECORDED_SPECIMEN_JSON: &str = r#"{
 "pins": {
  "runtime": "neon-decode/0.1.0/mini,lean,keepsake,room-turn/cpu/keepsake-f32/1/kernel-sha256:9c0607970046de2464cf69f429b37ca673341c2cf1b0ea256d85c045fada7983/exe-sha256:9c0607970046de2464cf69f429b37ca673341c2cf1b0ea256d85c045fada7983",
  "features": "mini,lean,keepsake,room-turn",
  "backend": "cpu",
  "library_version": "keepsake-f32/1",
  "kernel_sha256": "9c0607970046de2464cf69f429b37ca673341c2cf1b0ea256d85c045fada7983",
  "model": "blake3:afbfeda3aeac1e7f981c9238abdf6df2b53556542c856ec0891faaecc6f0750a",
  "tokenizer": "blake3:afbfeda3aeac1e7f981c9238abdf6df2b53556542c856ec0891faaecc6f0750a",
  "template": "none"
 },
 "hello": {
  "schema": 1,
  "model": "blake3:afbfeda3aeac1e7f981c9238abdf6df2b53556542c856ec0891faaecc6f0750a",
  "worker": {
   "kind": "neon-decode",
   "backend": "cpu",
   "identity": {
    "runtime": "neon-decode/0.1.0/mini,lean,keepsake,room-turn/cpu/keepsake-f32/1/kernel-sha256:9c0607970046de2464cf69f429b37ca673341c2cf1b0ea256d85c045fada7983/exe-sha256:9c0607970046de2464cf69f429b37ca673341c2cf1b0ea256d85c045fada7983",
    "features": "mini,lean,keepsake,room-turn",
    "backend": "cpu",
    "library_version": "keepsake-f32/1",
    "kernel_sha256": "9c0607970046de2464cf69f429b37ca673341c2cf1b0ea256d85c045fada7983",
    "model": "blake3:afbfeda3aeac1e7f981c9238abdf6df2b53556542c856ec0891faaecc6f0750a",
    "tokenizer": "blake3:afbfeda3aeac1e7f981c9238abdf6df2b53556542c856ec0891faaecc6f0750a",
    "template": "none",
    "backend_epoch": "061edb28a15073358c640a67271034cd"
   },
   "build_evidence": "unknown"
  },
  "epoch": "061edb28a15073358c640a67271034cd",
  "versions": {
   "neon-decode": "0.1.0",
   "kernel": "keepsake-f32/1"
  },
  "stats": {
   "gpu_bytes": 0,
   "cache_pages": 0
  },
  "capabilities": {
   "ops": [
    "hello",
    "generate",
    "cancel",
    "stats",
    "drain",
    "shutdown"
   ],
   "input_encodings": [
    "text_json"
   ],
   "stream": true,
   "tool_calls": false,
   "token_ids": true,
   "drafting": {
    "kinds": []
   },
   "scheduling": {
    "minor": 3,
    "policy": "fifo",
    "chunked_prefill": false,
    "update": false
   }
  }
 },
 "qualify": {
  "outcome": "done",
  "model": "blake3:afbfeda3aeac1e7f981c9238abdf6df2b53556542c856ec0891faaecc6f0750a",
  "message": {
   "role": "assistant",
   "content": "m"
  },
  "finish_reason": "length",
  "usage": {
   "prompt_tokens": 1,
   "completion_tokens": 1,
   "total_tokens": 2,
   "inference_calls": [
    {
     "worker": {
      "kind": "neon-decode",
      "backend": "cpu",
      "identity": {
       "runtime": "neon-decode/0.1.0/mini,lean,keepsake,room-turn/cpu/keepsake-f32/1/kernel-sha256:9c0607970046de2464cf69f429b37ca673341c2cf1b0ea256d85c045fada7983/exe-sha256:9c0607970046de2464cf69f429b37ca673341c2cf1b0ea256d85c045fada7983",
       "features": "mini,lean,keepsake,room-turn",
       "backend": "cpu",
       "library_version": "keepsake-f32/1",
       "kernel_sha256": "9c0607970046de2464cf69f429b37ca673341c2cf1b0ea256d85c045fada7983",
       "model": "blake3:afbfeda3aeac1e7f981c9238abdf6df2b53556542c856ec0891faaecc6f0750a",
       "tokenizer": "blake3:afbfeda3aeac1e7f981c9238abdf6df2b53556542c856ec0891faaecc6f0750a",
       "template": "none",
       "backend_epoch": "061edb28a15073358c640a67271034cd"
      },
      "build_evidence": "unknown"
     },
     "output_tokens": 1,
     "end_reason": "length",
     "ttft_us": 350
    }
   ]
  },
  "timings": {
   "prompt_n": 1,
   "predicted_n": 1,
   "admission_wait_ms": 0.166
  },
  "stats": {
   "gpu_bytes": 0,
   "cache_pages": 0
  },
  "scheduling": {
   "policy": "fifo",
   "work_class": "foreground",
   "priority": 0,
   "revision": 0,
   "paused": false
  }
 }
}
"#;

#[test]
fn recorded_specimen_hello_and_qualify_ready() {
    let recorded = serde_json::from_str::<Value>(RECORDED_SPECIMEN_JSON).unwrap();
    let pins = &recorded["pins"];
    let hello = &recorded["hello"];
    let qualify = &recorded["qualify"];
    let epoch = hello["epoch"].as_str().unwrap();
    assert!(neon::hello_agrees(hello, Some(epoch), pins, true));
    let (frame, input) =
        qualification_frame(hello, Some(TEXT_JSON), PROBE, 3).unwrap();
    assert_eq!(frame.v, 1);
    assert_eq!(frame.op, "generate");
    assert_eq!(frame.request_id, PROBE);
    assert_eq!(frame.epoch, Some(epoch));
    assert_eq!(input.as_slice(), br#"{"text":""}"#.as_slice());
    assert_eq!(
        serde_json::from_slice::<Value>(&input).unwrap(),
        json!({"text": ""})
    );
    assert_eq!(frame.body["input"]["encoding"], TEXT_JSON);
    assert_eq!(frame.body["params"], json!({"temperature": 0, "max_tokens": 1}));
    assert_eq!(frame.body["stream"], false);
    let envelope = json!({"v": 1, "op": "final", "request_id": PROBE, "epoch": epoch, "body": qualify});
    assert_eq!(
        judge_text(hello, pins, true, PROBE, &reply(&envelope)),
        Readiness::Ready
    );
    let mut bad_pins = pins.clone();
    bad_pins["features"] = json!(["mini", "lean", "keepsake", "room-turn"]);
    let mut bad_hello = hello.clone();
    bad_hello["worker"]["identity"]["features"] = bad_pins["features"].clone();
    assert!(!neon::hello_agrees(&bad_hello, Some(epoch), &bad_pins, true));
    assert_ne!(
        judge_text(&bad_hello, &bad_pins, true, PROBE, &reply(&envelope)),
        Readiness::Ready
    );
}
