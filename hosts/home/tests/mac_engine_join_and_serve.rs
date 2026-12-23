//! A machine that joins a vault serves it from its own door (`mac-engine-joins-a-vault-and-serves-it`): two programs,
//! the second joined at the level every joining machine starts with. Nothing here asks which system it runs on, a Mac
//! or another, nor what carries the link between the two.

use proofs_host::joined::Joined;
use proofs_host::program::{Home, note, task, wait_for, word};
use serde_json::{Value, json};

const PACKS: [&str; 3] = ["notes", "talk", "tasks"];

fn room_read(room: &Value) -> Value {
    json!({"room": room, "after": null, "rows": 8})
}

/// The room, the tasks and the note that were opened at the joined machine are read there with the link cut, as the
/// first machine answers them. Of a note nobody opened there it holds the title and no words.
#[test]
fn a_joined_machine_answers_what_it_opened_while_the_link_is_cut() {
    let pair = Joined::with(&PACKS);
    let mia = pair.member("mia");
    let (first, second) = (&pair.first, &pair.second);
    let room = first.room(&[&mia]);
    let turn = first.post(&room, "The kiln is lit.", json!([]));
    first.by(&mia, "talk.turn.post", turn);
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
}

/// A turn posted at the first machine while the link is cut is in the joined machine's answer once the link is back,
/// for a reader who asks the joined machine alone.
#[test]
fn a_turn_posted_at_the_first_machine_is_read_at_the_joined_one_once_the_link_is_back() {
    let pair = Joined::with(&PACKS);
    let mia = pair.member("mia");
    let (first, second) = (&pair.first, &pair.second);
    let room = first.room(&[&mia]);
    let post = |words: &str| {
        let turn = first.post(&room, words, json!([]));
        first.by(&mia, "talk.turn.post", turn);
    };
    let reads = |words: &str| {
        let answer = second.call_as(&mia, &second.place, "talk.read.room", room_read(&room));
        let turns = &answer["result"]["output"]["turns"];
        turns.to_string().contains(words)
    };
    post("The kiln is lit.");
    wait_for("the room at the joined machine", || {
        reads("The kiln is lit.").then_some(())
    });
    pair.cut();
    post("The bowls are in.");
    assert!(reads("The kiln is lit.") && !reads("The bowls are in."));
    pair.mend();
    wait_for("the new turn at the joined machine", || {
        reads("The bowls are in.").then_some(())
    });
}

/// A note written at the joined machine while the link is cut is read at the first machine once the link is back.
#[test]
fn a_note_written_at_the_joined_machine_reaches_the_first_once_the_link_is_back() {
    let pair = Joined::with(&PACKS);
    let mia = pair.member("mia");
    let (first, second) = (&pair.first, &pair.second);
    pair.cut();
    let words = "The blue one runs.";
    let written = note("observation", "Glaze", words, &[]);
    let written = second.by(&mia, "notes.create", written);
    let view = json!({"note": written["note"]});
    let at_first = || first.call_as(&mia, &first.place, "notes.brief.view", view.clone());
    assert_eq!(word(&at_first()), "notes.no_such_note");
    pair.mend();
    let read = wait_for("the note at the first machine", || {
        Some(at_first()).filter(|answer| answer["result"]["answer"] == "done")
    });
    assert_eq!(read["result"]["output"]["text"], words);
}
