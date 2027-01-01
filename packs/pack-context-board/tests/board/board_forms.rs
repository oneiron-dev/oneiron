//! Read a JSON layout edit through the live door and compare its JSON and postcard answers.
use crate::fixtures::home;
use host_node::door::{ask, door_in};
use pack_context_board::forms::{LayoutStaged, names};
use pack_context_board::verbs;
use proofs_host::{Build, program::wait_within};
use serde_json::json;
use std::os::unix::net::UnixStream;
use std::time::Duration;

#[test]
fn the_door_reads_a_layout_edit_as_json_and_answers_the_staged_count() {
    let declaration = pack_context_board::declaration();
    let set = declaration
        .verbs
        .iter()
        .find(|v| v.name == verbs::LAYOUT_SET)
        .unwrap();
    assert_eq!(set.output, names::LAYOUT_STAGED);
    let build = Build::default()
        .with_pack(declaration, pack_context_board::body())
        .opening_with(|opening| {
            opening
                .forms
                .push(pack_context_board::forms::<host_node::forms::Forms>)
        });
    let mut vault = crate::support::installed(build);
    let door = door_in(&vault.machine.keys());
    let client = std::thread::spawn({
        let door = door.clone();
        move || {
            wait_within(Duration::from_secs(30), "board door", || {
                UnixStream::connect(&door).ok()
            });
            let params = json!({
                "verb":verbs::LAYOUT_SET.as_str(),
                "args":{"edits":[{"Share":{"section":"tasks","percent":10}}]},
                "place":home(),
                "call":"stage a share"
            });
            let answer = ask(&door, "call", &params);
            ask(&door, "stop", &json!({})).expect("door stops");
            answer.expect("the door answers the call")
        }
    });
    vault.host().serve(&door).expect("serve until stop");
    let answer = client.join().unwrap();
    let result = &answer["result"];
    assert_eq!(result["answer"], "done", "{answer}");
    let staged: LayoutStaged = serde_json::from_value(result["output"].clone()).unwrap();
    assert_eq!(staged.staged, 1);
    let raw = result["output_raw"].as_str().unwrap();
    let bytes = core_pack_api::base::hex::decode_vec_any_case(raw).unwrap();
    assert_eq!(proofs_host::decode::<LayoutStaged>(&bytes), staged);
}
