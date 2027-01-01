//! Two hosts of one vault, each the real program at its own door, the path between them nothing but the two sockets
//! (`--peer <machine>=<door>`).

use super::side::Side;
use proofs_host::output_of;
use proofs_host::program::{output, said, text, wait_for, world};
use serde_json::{Value, json};

#[test]
fn a_key_made_on_the_joined_machine_and_enrolled_on_the_first_speaks_on_the_joined_machine() {
    let (mut a, mut b) = (
        Side::made(&["--first-person", "Ann"]),
        Side::made(&["--joining"]),
    );
    a.serve(&[]);
    let first = a.status();
    b.serve(&[
        "--peer",
        &format!("{}={}", text(&first["machine"]), a.door().display()),
    ]);
    let joined = a.pair(&first, &b);
    a.serve(&[
        "--peer",
        &format!("{}={}", text(&joined), b.door().display()),
    ]);
    a.admit(&joined, &b, &first);

    let folder = b.machine.folder().join("ann");
    let folder = folder.to_str().unwrap();
    let made = said(output_of(&mut b.command(&[
        "key",
        "new",
        folder,
        "--person",
        text(&first["first_person"]),
    ])));
    let made: Value = serde_json::from_str(&made).unwrap();
    // A change of keys is held for the Owner's own confirm.
    let enrol = a.call("people.enrol_key", made["enrol_key"].clone());
    assert_eq!(enrol["result"]["answer"], "held", "{enrol}");
    let asked = output(a.call("checkin.open_asks", Value::Null))[0].take();
    let confirm = json!({"ask": asked["ask"], "effect": asked["effect"], "reply": "ApproveOnce", "proof": "ConfirmByHand"});
    output(a.call("checkin.answer", confirm));
    let record = json!({
        "kind": "memory.record", "text": "the Owner's own key writes here", "fields": {}, "source": "UserStated",
        "level": 0, "written_from": [], "origin": [1, 2],
    });
    let (record, place) = (record.to_string(), world().to_string());
    let write = [
        "--as",
        folder,
        "call",
        "memory.put_record",
        &record,
        "--place",
        &place,
    ];
    wait_for("the write with the new key", || {
        output_of(&mut b.command(&write))
            .status
            .success()
            .then_some(())
    });
}
