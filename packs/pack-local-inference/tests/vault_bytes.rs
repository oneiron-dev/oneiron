//! Cross-pack wire checks and a CPU peer made only of v1 frames in memory.

use core_pack_api::base::register::Name;
use core_pack_api::rows::store::BlobHash;
use pack_local_inference::exl3_frame::{
    IncomingFrame, OutgoingFrame, encode_frame, read_frame, region,
};
use pack_local_inference::vault_bytes::{
    Branch, ContinuationReply, ContinuationRequest, Refusal, decode_request,
};
use pack_model_routing::continuation as routing;
use proptest::prelude::*;
use serde_json::{Value, from_value, json};

fn request(bytes: &[u8]) -> routing::ContinuationRequest {
    routing::ContinuationRequest {
        hash: BlobHash::of(bytes),
        size: bytes.len() as u64,
        bytes: bytes.to_vec(),
        text: " \"月\"\n".into(),
        temperature: 1.25,
        top_k: 13,
        top_p: 0.625,
        max_output_tokens: 19,
        seed: u32::MAX - 1,
        n: 3,
    }
}

proptest! {}

fn frame(op: &str, request_id: u64, body: Value) -> IncomingFrame {
    let bytes = encode_frame(&OutgoingFrame {
        v: 1,
        op,
        request_id,
        epoch: Some("epoch-1"),
        body,
    })
    .unwrap();
    let (incoming, used) = read_frame(&bytes).unwrap().unwrap();
    assert_eq!(used, bytes.len());
    assert_eq!(incoming.op, op);
    assert_eq!(incoming.request_id, request_id);
    assert_eq!(incoming.epoch.as_deref(), Some("epoch-1"));
    incoming
}

// One generate per seed. Only the text rides in the region; the caller, not the worker, owns n.
fn dispatch(
    operation: &Name,
    bytes: &[u8],
    calls: &mut Vec<IncomingFrame>,
) -> Result<(ContinuationRequest, ContinuationReply), Refusal> {
    let req = decode_request(operation, bytes)?;
    let input = serde_json::to_vec(&json!({"text":req.text})).unwrap();
    let mut seed = req.seed;
    let mut branches = Vec::new();
    for id in 1..=u64::from(req.n) {
        let generate = frame(
            "generate",
            id,
            json!({
                "input":region(id, input.len() as u64, "text_json"),
                "params":{"temperature":req.temperature,"top_k":req.top_k,"top_p":req.top_p,
                          "max_tokens":req.max_output_tokens,"seed":seed},
                "stream":false
            }),
        );
        let draw = from_value(generate.body["params"]["seed"].clone()).unwrap();
        calls.push(generate);
        let (suffix, reason) = if id == 2 {
            ("\t猫\n", "length")
        } else {
            ("", "stop")
        };
        let answer = frame(
            "final",
            id,
            json!({
                "message":{"role":"assistant","content":suffix},"finish_reason":reason,
                "usage":{"inference_calls":[{"end_reason":reason,"worker":{"kind":"neon-decode","backend":"cpu"}}]}
            }),
        );
        let call = &answer.body["usage"]["inference_calls"][0];
        assert_eq!(call["end_reason"], answer.body["finish_reason"]);
        assert_eq!(call["worker"]["backend"], "cpu");
        branches.push(Branch {
            seed: draw,
            text: from_value(answer.body["message"]["content"].clone()).unwrap(),
            finish: from_value(answer.body["finish_reason"].clone()).unwrap(),
        });
        seed = if seed == u32::MAX - 1 { 0 } else { seed + 1 };
    }
    let reply = ContinuationReply {
        hash: req.hash,
        branches,
    };
    Ok((req, reply))
}

fn refused(operation: &Name, bytes: &[u8]) {
    let mut calls = Vec::new();
    assert!(dispatch(operation, bytes, &mut calls).is_err());
    assert!(calls.is_empty());
}
