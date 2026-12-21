//! Cross-pack wire checks and a CPU peer made only of v1 frames in memory.

use core_pack_api::base::register::Name;
use core_pack_api::rows::store::BlobHash;
use pack_local_inference::exl3_frame::{
    IncomingFrame, OutgoingFrame, encode_frame, read_frame, region,
};
use pack_local_inference::vault_bytes::{
    Branch, BranchFinish, ContinuationReply, ContinuationRequest, Refusal, decode_request,
    encode_answer,
};
use pack_model_routing::{continuation as routing, port};
use proptest::prelude::*;
use serde_json::{Value, from_value, json, to_value};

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

const FILE: &[u8] = b"GGUF\x03\0\0\0\x01\xfe";

proptest! {
    #[test]
    fn both_packs_agree_on_every_field_and_the_order_of_draws(
        text in any::<String>(), seed in 0..u32::MAX,
        temperature in 0u16..4096, top_k in any::<u32>(), top_p in 1u8..=64,
        max_output_tokens in 1..=u32::MAX,
        results in prop::collection::vec((any::<String>(), any::<bool>()), 1..8),
    ) {
        let routed = routing::ContinuationRequest {
            text, temperature: f32::from(temperature) / 128.0, top_k, top_p: f32::from(top_p) / 64.0,
            max_output_tokens, seed, n: results.len() as u32, ..request(FILE)
        };
        let bytes = postcard::to_allocvec(&routed).unwrap();
        let local = decode_request(&port::CONTINUE, &bytes).unwrap();
        prop_assert_eq!(postcard::to_allocvec(&local).unwrap(), bytes);
        let json = to_value(&routed).unwrap();
        prop_assert_eq!(to_value(&local).unwrap(), json.clone());
        prop_assert_eq!(from_value::<ContinuationRequest>(json).unwrap(), local.clone());

        let branches = results.into_iter().enumerate().map(|(i, (text, stopped))| routing::Branch {
            seed: ((u64::from(seed) + i as u64) % 4_294_967_295) as u32,
            text,
            finish: if stopped { routing::BranchFinish::Stop } else { routing::BranchFinish::Length },
        }).collect();
        let answer = routing::ContinuationReply {hash:routed.hash, branches};
        let wire = postcard::to_allocvec(&answer).unwrap();
        let (reply, rest) = postcard::take_from_bytes::<ContinuationReply>(&wire).unwrap();
        prop_assert!(rest.is_empty());
        prop_assert_eq!(to_value(&reply).unwrap(), to_value(&answer).unwrap());
        prop_assert_eq!(encode_answer(&local, &reply).unwrap(), wire);
    }
}

#[test]
fn local_forms_refuse_unknown_fields_and_invalid_finishes() {
    let mut request = to_value(request(FILE)).unwrap();
    request["extra"] = json!(true);
    assert!(from_value::<ContinuationRequest>(request).is_err());
    let reply = json!({"hash":BlobHash::of(FILE).to_hex(),"branches":[{"seed":1,"text":"","finish":"stop"}]});
    let mut changed = reply.clone();
    changed["branches"][0]["extra"] = json!(false);
    assert!(from_value::<ContinuationReply>(changed).is_err());
    let mut changed = reply.clone();
    changed["branches"][0]["finish"] = json!("cancelled");
    assert!(from_value::<ContinuationReply>(changed).is_err());
    let mut changed = reply;
    changed["extra"] = json!(false);
    assert!(from_value::<ContinuationReply>(changed).is_err());
}

#[test]
fn json_does_not_accept_postcard_positions_or_alternate_field_encodings() {
    let mut request = to_value(request(FILE)).unwrap();
    request["bytes"] = json!("GGUF");
    let json = serde_json::to_vec(&request).unwrap();
    assert!(serde_json::from_slice::<ContinuationRequest>(&json).is_err());
    assert!(serde_json::from_slice::<routing::ContinuationRequest>(&json).is_err());
    let hash = BlobHash::of(FILE).to_hex();
    for value in [
        json!([hash, []]),
        json!({"hash":hash,"branches":[[0,"","stop"]]}),
        json!({"hash":hash,"branches":[{"seed":0,"text":"","finish":{"stop":null}}]}),
    ] {
        assert!(from_value::<ContinuationReply>(value.clone()).is_err());
        assert!(from_value::<routing::ContinuationReply>(value).is_err());
    }
}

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

#[test]
fn only_the_complete_ordered_cpu_finals_answer_the_request() {
    let wire = postcard::to_allocvec(&request(FILE)).unwrap();
    let mut calls = Vec::new();
    let (req, reply) = dispatch(&port::CONTINUE, &wire, &mut calls).unwrap();
    assert_eq!(calls.len(), 3);
    for (call, seed) in calls.iter().zip([u32::MAX - 1, 0, 1]) {
        assert_eq!(
            call.body,
            json!({
                "input": {"buffer_id":call.request_id,"offset":0,"fd_index":0,
                          "length":serde_json::to_vec(&json!({"text":" \"月\"\n"})).unwrap().len(),"encoding":"text_json"},
                "params":{"temperature":1.25,"top_k":13,"top_p":0.625,"max_tokens":19,"seed":seed},
                "stream":false
            })
        );
    }
    assert_eq!(reply.branches[0].finish, BranchFinish::Stop);
    assert_eq!(reply.branches[1].finish, BranchFinish::Length);
    assert_eq!(reply.branches[1].text, "\t猫\n");
    assert_eq!(reply.branches[2].text, reply.branches[0].text);
    let bytes = encode_answer(&req, &reply).unwrap();
    let (answer, rest) = postcard::take_from_bytes::<routing::ContinuationReply>(&bytes).unwrap();
    assert!(rest.is_empty());
    assert_eq!(to_value(answer).unwrap(), to_value(&reply).unwrap());

    let mut wrong = reply.clone();
    wrong.hash = BlobHash::of(b"other");
    assert!(encode_answer(&req, &wrong).is_err());
    let mut short = reply.clone();
    short.branches.pop();
    assert!(encode_answer(&req, &short).is_err());
    let mut extra = reply.clone();
    extra.branches.push(Branch {
        seed: 2,
        ..reply.branches[0].clone()
    });
    assert!(encode_answer(&req, &extra).is_err());
    let mut reordered = reply.clone();
    reordered.branches.swap(0, 2);
    assert!(encode_answer(&req, &reordered).is_err());
    let mut skipped = reply;
    skipped.branches[1].seed = u32::MAX;
    assert!(encode_answer(&req, &skipped).is_err());
}

fn refused(operation: &Name, bytes: &[u8]) {
    let mut calls = Vec::new();
    assert!(dispatch(operation, bytes, &mut calls).is_err());
    assert!(calls.is_empty());
}

#[test]
fn only_a_whole_verified_file_on_continue_reaches_the_peer() {
    let good = request(FILE);
    let mut bytes = postcard::to_allocvec(&good).unwrap();
    for operation in [port::SERVE, port::DESCRIBE, Name::new("other.continue")] {
        refused(&operation, &bytes);
    }
    refused(&port::CONTINUE, &bytes[..bytes.len() - 1]);
    bytes.push(0);
    refused(&port::CONTINUE, &bytes);

    let mut corrupt = good.clone();
    corrupt.bytes[8] ^= 1;
    let mut wrong_size = good.clone();
    wrong_size.size += 1;
    let mut zero = good;
    zero.size = 0;
    for bad in [
        corrupt,
        wrong_size,
        zero,
        request(b""),
        request(b"GGUF\x03\0\0"),
        request(b"GGUX\x03\0\0\0"),
        request(b"GGUF\x02\0\0\0"),
        request(b"GGUF\0\0\0\x03"),
        request(b"GGUF\x03\0\0\x01"),
    ] {
        refused(&port::CONTINUE, &postcard::to_allocvec(&bad).unwrap());
    }
}

#[test]
fn invalid_draws_do_not_dispatch_and_valid_extremes_are_not_capped() {
    let reject = |bad| refused(&port::CONTINUE, &postcard::to_allocvec(&bad).unwrap());
    for temperature in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.1] {
        reject(routing::ContinuationRequest {
            temperature,
            ..request(FILE)
        });
    }
    for top_p in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.01, 0.0, -0.1] {
        reject(routing::ContinuationRequest {
            top_p,
            ..request(FILE)
        });
    }
    reject(routing::ContinuationRequest {
        max_output_tokens: 0,
        ..request(FILE)
    });
    reject(routing::ContinuationRequest {
        seed: u32::MAX,
        ..request(FILE)
    });
    reject(routing::ContinuationRequest {
        n: 0,
        ..request(FILE)
    });

    for (text, temperature, top_k, top_p, max_output_tokens) in [
        ("", 0.0, 0, 1.0, 1),
        (" \n", f32::MAX, u32::MAX, f32::MIN_POSITIVE, u32::MAX),
    ] {
        let valid = routing::ContinuationRequest {
            text: text.into(),
            temperature,
            top_k,
            top_p,
            max_output_tokens,
            seed: 0,
            n: 1,
            ..request(&FILE[..8])
        };
        let wire = postcard::to_allocvec(&valid).unwrap();
        let decoded = decode_request(&port::CONTINUE, &wire).unwrap();
        assert_eq!(postcard::to_allocvec(&decoded).unwrap(), wire);
    }
}
