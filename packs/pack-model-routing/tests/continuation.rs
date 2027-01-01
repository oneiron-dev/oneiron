//! The by-value operation coexists with the two ordinary slot operations.

use core_pack_api::rows::store::BlobHash;
use pack_model_routing::continuation::{Branch, BranchFinish, ContinuationReply, ContinuationRequest};
#[path = "../../test_slot.rs"]
pub mod slot;
use pack_model_routing::forms::{CallKind, Finish, ModelHere, Role, SlotAnswer, SlotDescribed, Terminal};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{from_value, json, to_value};

fn check_bytes<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: &T, wire: &[u8]) {
    assert_eq!(postcard::to_allocvec(value).unwrap(), wire);
    let (decoded, rest) = postcard::take_from_bytes::<T>(wire).unwrap();
    assert!(rest.is_empty());
    assert_eq!(&decoded, value);
}

#[test]
fn ordinary_filler_frames_keep_their_positional_bytes() {
    let mut request = slot::request(CallKind::Embed, "m", "p", "c");
    request.route.base_path = "/".into();
    request.messages.push(slot::message(Role::User, "x"));
    request.params.insert("k".into(), "v".into());
    request.schema = Some("s".into());
    request.limits.streaming = true;
    request.limits.context_tokens = 100;
    request.limits.max_output_tokens = 9;
    request.raw_controls.push("r".into());
    let answer = SlotAnswer::Served {
        parts: vec![slot::text("y")],
        terminal: Terminal { finish: Finish::Length, usage: None, model_answered: Some("m".into()), partial: None },
    };
    let described = SlotDescribed {
        models: vec![ModelHere { model: "m".into(), ready: true, kinds: vec![CallKind::Embed] }],
        serve_keeps_no_answer: true,
    };
    check_bytes(
        &request,
        b"\x01\x01m\x01p\x01c\0\x01/\0\
        \x01\x01\x01\0\x01x\0\
        \0\x01\x01k\x01v\0\x01\x01s\0\
        \x01\0\0\0\0\0\0\x64\x09\0\0\0\
        \0\x01\x01r",
    );
    check_bytes(&answer, b"\0\x01\0\x01y\0\x01\0\x01\x01m\0");
    check_bytes(&described, b"\x01\x01m\x01\x01\x01\x01");
}

#[test]
fn continuation_forms_are_exact_in_postcard_and_json() {
    let bytes = b"GGUF\x03\0\0\0\xff";
    let hash = BlobHash::of(bytes);
    let seed = u32::MAX - 1;
    for text in ["", " \t\n"] {
        let request = ContinuationRequest {
            hash,
            size: 9,
            bytes: bytes.to_vec(),
            text: text.into(),
            temperature: 1.5,
            top_k: 7,
            top_p: 0.75,
            max_output_tokens: 139,
            seed,
            n: 2,
        };
        let positional = (
            hash,
            9_u64,
            bytes.as_slice(),
            text,
            1.5_f32,
            7_u32,
            0.75_f32,
            139_u32,
            seed,
            2_u32,
        );
        check_bytes(&request, &postcard::to_allocvec(&positional).unwrap());
        let mut object = json!({
            "hash":hash.to_hex(), "size":9, "bytes":bytes, "text":text,
            "temperature":1.5, "top_k":7, "top_p":0.75, "max_output_tokens":139, "seed":seed, "n":2
        });
        assert_eq!(to_value(&request).unwrap(), object);
        assert_eq!(
            from_value::<ContinuationRequest>(object.clone()).unwrap(),
            request
        );
        object["other"] = json!(true);
        assert!(from_value::<ContinuationRequest>(object).is_err());
    }

    let reply = ContinuationReply {
        hash,
        branches: vec![
            Branch {
                seed,
                text: "".into(),
                finish: BranchFinish::Stop,
            },
            Branch {
                seed: 0,
                text: " \n".into(),
                finish: BranchFinish::Length,
            },
        ],
    };
    let positional = (hash, vec![(seed, "", 0_u32), (0, " \n", 1_u32)]);
    check_bytes(&reply, &postcard::to_allocvec(&positional).unwrap());
    let object = json!({"hash":hash.to_hex(),"branches":[
        {"seed":seed, "text":"", "finish":"stop"},
        {"seed":0, "text":" \n", "finish":"length"}
    ]});
    assert_eq!(to_value(&reply).unwrap(), object);
    assert_eq!(
        from_value::<ContinuationReply>(object.clone()).unwrap(),
        reply
    );
    for (pointer, bad) in [
        ("/hash", json!("A".repeat(64))),
        ("/hash", json!("ab")),
        ("/branches/0/finish", json!("Stop")),
    ] {
        let mut changed = object.clone();
        *changed.pointer_mut(pointer).unwrap() = bad;
        assert!(from_value::<ContinuationReply>(changed).is_err());
    }
    for pointer in ["", "/branches/1"] {
        let mut changed = object.clone();
        changed.pointer_mut(pointer).unwrap()["extra"] = json!(0);
        assert!(from_value::<ContinuationReply>(changed).is_err());
    }
}
