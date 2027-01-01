use core_base::fingerprint::Id;
use core_gate::effect::{SendOutcome, WireRequest};
use core_pack_api::FarAnswer;
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn request(act: Id, dir: &Path, command: &str, owners: bool) -> WireRequest {
    let payload = json!({"worktree": dir, "command": command, "env": [], "keep": 20, "tree": false, "owners": owners, "fenced": !owners});
    WireRequest {
        act,
        number: 0,
        destination: "@this-machine".into(),
        method: "POST".into(),
        path: "/program/run".into(),
        query: vec![],
        headers: vec![],
        header: None,
        payload: payload.to_string().into_bytes(),
        is_look_up: false,
        within_ms: None,
    }
}

pub(super) fn encode(request: &WireRequest) -> Vec<u8> {
    postcard::to_allocvec(request).unwrap()
}

pub(super) fn body(outcome: SendOutcome) -> Value {
    let SendOutcome::Sent { answer } = outcome else {
        panic!("sent: {outcome:?}")
    };
    serde_json::from_slice(&FarAnswer::read(&answer).unwrap().body).unwrap()
}
