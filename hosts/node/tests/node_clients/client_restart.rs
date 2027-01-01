//! One held connection that outlives the host's restarts (`answers::restart::Restarting`): a read whose reply was lost
//! is told again, proved afresh; a write that may have been applied never is; what does not read is not sent.

use host_door_client::answers::RawAnswer;
use host_door_client::answers::restart::Restarting;
use host_door_client::keys::OWN_KEY_FILE;
use proofs_host::native::{StandInDoor, any_challenge};
use serde_json::{Value, json};
use std::io::ErrorKind;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A door that hangs up at the `n`-th request it is told, and answers every other.
fn hangs_up_at(n: usize) -> StandInDoor {
    let told = AtomicUsize::new(0);
    StandInDoor::new(move |method, _| match method {
        _ if told.fetch_add(1, Ordering::SeqCst) + 1 == n => Value::Null,
        "challenge" => json!({"result": any_challenge()}),
        _ => json!({"result": {"answer": "done", "output_raw": "", "receipt": {}}}),
    })
}

#[test]
fn a_lost_reply_is_asked_for_again_only_for_a_read() {
    let challenge = "challenge";
    let call = "call";
    let recovered = &[challenge, challenge, call][..];
    let retried = &[challenge, call, challenge, call][..];
    let once = &[challenge, call][..];
    for (verb, at, expected) in [
        ("memory.put_record", 1, recovered),
        ("people.read", 2, retried),
        ("memory.put_record", 2, once),
    ] {
        let door = hangs_up_at(at);
        let mut client = Restarting::connect(&door.door, door.key_folder()).unwrap();
        let request = json!({"verb":verb,"call":"named","args_raw":"00"});
        let reply = client.call(&request.to_string()).unwrap();
        let heard = door.heard();
        assert!(heard.iter().all(|(_, args)| args["call"] == "named"));
        let methods: Vec<_> = heard.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(methods, expected);
        match reply {
            RawAnswer::Reached { line, output } => {
                assert_ne!(expected, once);
                assert_eq!(output, Some(vec![]));
                assert!(line.ends_with(b"}\n"));
            }
            RawAnswer::NotReached { call } => {
                assert_eq!(expected, once);
                assert_eq!(call, "named");
            }
        }
    }
}

#[test]
fn what_does_not_read_fails_before_anything_is_sent() {
    let door = hangs_up_at(0);
    let folder = door.key_folder();
    let none = Restarting::connect(&door.door, folder.join("no folder"));
    assert_eq!(none.err().unwrap().kind(), ErrorKind::InvalidInput);
    let mut client = Restarting::connect(&door.door, &folder).unwrap();
    let mut refused = |params: &str| {
        let kind = client.call(params).map(|_| ()).unwrap_err().kind();
        assert_eq!(kind, ErrorKind::InvalidInput, "{params}");
    };
    for params in [
        r#"["people.read"]"#,
        r#"{"verb":"people.read","as":null}"#,
        r#"{"verb":"people.read","call":""}"#,
        r#"{"verb":"people.read","call":null}"#,
        r#"{"verb":"people.read","call":"x","call":"y"}"#,
        r#"{"verb":"people.read","verb":"memory.put_record"}"#,
        r#"{"verb":"people.read"} more"#,
    ] {
        refused(params);
    }
    // The key is read for each call: a folder that went bad fails the next one.
    std::fs::write(folder.join(OWN_KEY_FILE), "\"not a key\"\n").unwrap();
    refused(r#"{"verb":"people.read"}"#);
    assert!(door.heard().is_empty());
}
