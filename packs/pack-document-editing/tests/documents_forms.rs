#[path = "documents/pages.rs"]
mod pages;

use host_node::door::{ask, door_in};
use pack_document_editing::{
    body, declaration,
    forms::{DocumentSeen, ReadArgs, names},
};
use proofs_host::program::wait_within;
use serde_json::json;
use std::os::unix::net::UnixStream;
use std::time::Duration;

#[test]
fn read_tree_with_json_through_the_door_answers_document_seen() {
    let decl = declaration();
    let read = decl
        .verbs
        .iter()
        .find(|v| v.input == names::READ_ARGS && v.output == names::DOCUMENT_SEEN)
        .expect("typed tree read")
        .name
        .clone();
    let build = pages::build()
        .with_pack(decl, body())
        .opening_with(|opening| {
            opening.forms.push(pack_document_editing::forms);
        });
    let mut v = pages::install(build);
    let page = pages::write(
        &mut v,
        pages::PAGE,
        "heron",
        "the heron stood in the shallows",
        vec![],
    );
    let params = json!({
        "verb":read.as_str(),
        "place":pages::home(),
        "call":"read tree via door",
        "args":ReadArgs::Tree {entity:page.entity,archived:false},
    });
    let door = door_in(&v.machine.keys());
    let client = std::thread::spawn({
        let door = door.clone();
        move || {
            wait_within(Duration::from_secs(30), "documents door", || {
                UnixStream::connect(&door).ok()
            });
            let answer = ask(&door, "call", &params);
            let stop = ask(&door, "stop", &json!({}));
            (answer, stop)
        }
    });
    v.host().serve(&door).unwrap();
    let (answer, stop) = client.join().unwrap();
    v.close();
    assert_eq!(stop.unwrap()["result"]["stopping"], true);
    let answer = answer.unwrap();
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    let seen: DocumentSeen = serde_json::from_value(answer["result"]["output"].clone()).unwrap();
    let DocumentSeen::Tree {
        forks,
        proposals,
        head_moves,
        ..
    } = seen
    else {
        panic!("{seen:?}")
    };
    assert!(forks.is_empty() && proposals.is_empty() && head_moves.is_empty());
}
