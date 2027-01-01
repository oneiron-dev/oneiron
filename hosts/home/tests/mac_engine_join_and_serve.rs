//! A joined machine serves cached reads offline and catches up in both directions on reconnect
//! (`mac-engine-joins-a-vault-and-serves-it`).

use proofs_host::joined::Joined;
use proofs_host::program::{Home, note, task, wait_for, word};
use serde_json::{Value, json};

const PACKS: [&str; 3] = ["notes", "talk", "tasks"];

fn room_read(room: &Value) -> Value {
    json!({"room": room, "after": null, "rows": 8})
}

#[test]
fn a_joined_machine_keeps_opened_reads_and_exchanges_changes_after_reconnect() {
    let pair = Joined::with(&PACKS);
    let mia = pair.member("mia");
    let (first, second) = (&pair.first, &pair.second);
    let room = first.room(&[&mia]);
    let post = |words: &str| {
        let turn = first.post(&room, words, json!([]));
        first.by(&mia, "talk.turn.post", turn);
    };
    post("The kiln is lit.");
    first.by(&mia, "tasks.create", task("Stack the second firing"));
    let write = |title: &str, words: &str| {
        let note = note("observation", title, words, &[]);
        first.by(&mia, "notes.create", note)["note"].take()
    };
    let opened = write("Kiln", "It holds forty bowls.");
    let unopened = write("Glaze", "The blue one runs.");
    pair.named(&mia, "Glaze");

    let tasks =
        json!({"asked": null, "origin": null, "role": null, "live_only": false, "count": 0});
    let reads = [
        ("talk.read.room", room_read(&room), "The kiln is lit."),
        ("tasks.list", tasks, "Stack the second firing"),
        (
            "notes.brief.view",
            json!({"note": opened}),
            "It holds forty bowls.",
        ),
    ];
    let read = |at: &Home| {
        reads.each_ref().map(|(verb, args, words)| {
            let answer = at.by(&mia, verb, args.clone());
            assert!(answer.to_string().contains(words), "{verb}: {answer}");
            answer
        })
    };
    let there = read(first);
    assert_eq!(read(second), there, "opened over the link");
    pair.cut();
    assert_eq!(read(second), there, "held");
    let view = json!({ "note": unopened });
    let refused = second.call_as(&mia, &second.place, "notes.brief.view", view);
    assert_eq!(word(&refused), "notes.no_such_note");
    let reads = |words: &str| {
        let answer = second.call_as(&mia, &second.place, "talk.read.room", room_read(&room));
        let turns = &answer["result"]["output"]["turns"];
        turns.to_string().contains(words)
    };
    post("The bowls are in.");
    assert!(reads("The kiln is lit.") && !reads("The bowls are in."));
    let words = "Save the slip for the next firing.";
    let written = note("observation", "Slip", words, &[]);
    let written = second.by(&mia, "notes.create", written);
    let view = json!({"note": written["note"]});
    let at_first = || first.call_as(&mia, &first.place, "notes.brief.view", view.clone());
    assert_eq!(word(&at_first()), "notes.no_such_note");
    pair.mend();
    wait_for("the new turn at the joined machine", || {
        reads("The bowls are in.").then_some(())
    });
    let read = wait_for("the note at the first machine", || {
        Some(at_first()).filter(|answer| answer["result"]["answer"] == "done")
    });
    assert_eq!(read["result"]["output"]["text"], words);
}
