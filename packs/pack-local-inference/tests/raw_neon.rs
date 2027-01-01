//! In-memory codec peer for a pinned, text-only launch.

use pack_local_inference::{
    exl3_frame::{
        CHAT_JSON, FRAME_PAYLOAD_AT_MOST, FrameRefusal, IncomingFrame, OutgoingFrame,
        SCHEMA_VERSION, TEXT_JSON, encode_frame, read_frame, text_generate,
    },
    launch_identity::neon,
    runtime_probe::{Readiness, judge_text, qualification_frame},
};
use serde_json::{Value, json};

const PROBE: u64 = 7;

fn specimen() -> Value {
    serde_json::from_str(RECORDED_SPECIMEN_JSON).unwrap()
}

#[test]
fn cuda_hello_still_requires_verified_matching_launch_pins() {
    let recorded = specimen();
    let cpu = &recorded["pins"];
    let hello = &recorded["hello"];
    let epoch = hello["epoch"].as_str();
    let mut cuda = cpu.clone();
    cuda["backend"] = json!("cuda");
    let mut worker = hello.clone();
    worker["worker"]["backend"] = json!("cuda");
    worker["worker"]["identity"]["backend"] = json!("cuda");
    assert!(neon::hello_agrees(&worker, epoch, &cuda, true));
    assert!(!neon::hello_agrees(&worker, epoch, &cuda, false));
    assert!(!neon::hello_agrees(&worker, epoch, cpu, true));
    assert!(!neon::hello_agrees(hello, epoch, &cuda, true));
    worker["worker"]["identity"]["backend"] = json!("cpu");
    assert!(!neon::hello_agrees(&worker, epoch, &cuda, true));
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

#[test]
fn a_short_frame_waits_and_a_long_prefix_is_refused_before_its_payload() {
    let hello = OutgoingFrame {
        v: SCHEMA_VERSION,
        op: "hello",
        request_id: PROBE,
        epoch: None,
        body: json!({}),
    };
    let expected = framed(br#"{"v":1,"op":"hello","request_id":7,"body":{}}"#);
    assert_eq!(encode_frame(&hello).unwrap(), expected);

    let bytes = framed(br#"{"v":1,"op":"token","request_id":3,"body":{"t":"x"}}"#);
    assert_eq!(read_frame(&bytes[..5]), Ok(None));
    assert_eq!(read_frame(&bytes[..bytes.len() - 1]), Ok(None));
    assert_eq!(read(&bytes).request_id, 3);
    let length = FRAME_PAYLOAD_AT_MOST + 1;
    assert_eq!(
        read_frame(&length.to_be_bytes()),
        Err(FrameRefusal::TooLong { length })
    );
    let junk = framed(br#"["not","an","envelope"]"#);
    assert_eq!(read_frame(&junk), Err(FrameRefusal::NotThisCodec));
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

#[test]
fn chat_and_text_require_distinct_encodings() {
    let mut chat = specimen()["hello"].clone();
    chat["epoch"] = json!("process-1");
    chat["capabilities"]["input_encodings"] = json!(["chat_json"]);
    for model in ["example-model", "m"] {
        chat["model"] = json!(model);
        let (probe, input) = qualification_frame(&chat, None, PROBE, 3).unwrap();
        let conversation = json!({"messages":[{"role":"user","content":"Reply with one word."}]});
        assert_eq!(input, serde_json::to_vec(&conversation).unwrap());
        let body = json!({
            "input":{"buffer_id":3,"fd_index":0,"offset":0,"length":input.len(),"encoding":"chat_json"},
            "params":{"model":model,"temperature":0,"max_tokens":1,"chat_template_kwargs":{"enable_thinking":false}},
            "stream":false
        });
        let payload = format!(r#"{{"v":1,"op":"generate","request_id":7,"epoch":"process-1","body":{body}}}"#);
        assert_eq!(encode_frame(&probe).unwrap(), framed(payload.as_bytes()));
    }
    assert!(qualification_frame(&chat, Some(CHAT_JSON), PROBE, 3).is_some());
    assert!(qualification_frame(&chat, Some(TEXT_JSON), PROBE, 3).is_none());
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
    let recorded = specimen();
    let pins = &recorded["pins"];
    let hello = &recorded["hello"];
    let qualify = &recorded["qualify"];
    let epoch = hello["epoch"].as_str().unwrap();
    assert!(neon::hello_agrees(hello, Some(epoch), pins, true));
    let (frame, input) = qualification_frame(hello, Some(TEXT_JSON), PROBE, 3).unwrap();
    assert_eq!(frame.v, 1);
    assert_eq!(frame.op, "generate");
    assert_eq!(frame.request_id, PROBE);
    assert_eq!(frame.epoch, Some(epoch));
    assert_eq!(input.as_slice(), br#"{"text":""}"#.as_slice());
    assert_eq!(frame.body["input"]["encoding"], TEXT_JSON);
    assert_eq!(frame.body["params"], json!({"temperature": 0, "max_tokens": 1}));
    assert_eq!(frame.body["stream"], false);
    let envelope = json!({"v": 1, "op": "final", "request_id": PROBE, "epoch": epoch, "body": qualify});
    assert_eq!(judge_text(hello, pins, true, PROBE, &reply(&envelope)), Readiness::Ready);
    let mut bad_pins = pins.clone();
    bad_pins["features"] = json!(["mini", "lean", "keepsake", "room-turn"]);
    let mut bad_hello = hello.clone();
    bad_hello["worker"]["identity"]["features"] = bad_pins["features"].clone();
    assert!(!neon::hello_agrees(&bad_hello, Some(epoch), &bad_pins, true));
    assert_ne!(judge_text(&bad_hello, &bad_pins, true, PROBE, &reply(&envelope)), Readiness::Ready);
}
