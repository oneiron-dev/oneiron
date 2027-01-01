//! A task finished, set aside by a redo and taken by another worker opens that worker's turn with the result of the
//! earlier try, set aside, with its check and the reason it was set aside for; the starter's word chooses that, none
//! of it, or the whole history, and the native opening passes on only a word the hook knows.
#[path = "../src/native/opening.rs"]
pub(super) mod opening;

use host_node::hook::HANDOFF_VAR;
use opening::{Input, open};
use proofs_host::program::{Home, program, said, script, text, world};
use proofs_host::seats::id;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

const RESULT: &str = "the ledger balances";
const REASON: &str = "the totals are off by one";
const MEANS: &str = "every column is summed";
const LATER_MEANS: &str = "a later criterion that judged nothing";
const HANDED_BACK: &str = "log of the second try: run 7 red";
/// Set for the run of this test that opens the turn: the opening reads the starter's word from its own process.
const SCENE: &str = "REPEAT_TASK_START_SCENE";

fn open_in_this_process(scene: &Value) {
    let field = |name: &str| text(&scene[name]);
    let input = Input {
        program: Path::new(field("program")),
        door: Path::new(field("door")),
        key: Path::new(field("key")),
        builder: field("builder"),
        place: field("place"),
        room: field("room"),
        table: field("table"),
        session: field("session"),
        instructions: "approved instructions",
        contract: opening::PROGRAM_EDITS,
        entries: "entry descriptions",
        notice: None,
        reason: "go on with the rows given to me",
        brief: "verified brief",
        extracts: &[],
        window: 500_000,
        reserve: 4096,
        measure: |system, data| system.len() + data.len(),
    };
    let opened = open(&input).unwrap();
    assert!(!opened.system.contains("program.builder."));
    for operation in [
        r#"{before:"", after:JSON.stringify(change)}"#,
        "delete_file",
        "edit_batch",
        "create_file",
    ] {
        assert!(opened.system.contains(operation), "missing {operation}");
    }
    println!("{}", opened.data);
}

#[test]
fn the_native_opening_passes_on_only_a_choice_the_hook_knows() {
    if let Ok(scene) = std::env::var(SCENE) {
        return open_in_this_process(&serde_json::from_str(&scene).unwrap());
    }
    let home = Home::with(&["notes", "talk", "tasks"]);
    home.never_ask();
    let table = world();
    let [earlier, next] = ["earlier", "next"].map(|label| {
        let seat = home.seat(label);
        home.member(&seat);
        home.member_at(&seat, &table);
        seat
    });
    let room = home.room(&[&next]);
    let act = |seat, verb: &str, args: Value| {
        let told = home.call_as(seat, &table, verb, args);
        proofs_host::program::output(told)
    };
    let brief = json!({"objective": "balance the ledger", "intent": "", "limits": [], "read_first": [], "done_means": [MEANS], "ask_when": []});
    let task = &home.task(
        &table,
        "balance the ledger",
        Some(&earlier),
        json!({"brief": brief}),
    );
    let attempt = act(&earlier, "tasks.accept", json!({"task": task}))["attempt"].take();
    let judged = json!({"by": home.first_person(), "brief_revision": 1});
    act(
        &earlier,
        "tasks.finish",
        json!({"task": task, "attempt": attempt, "result": RESULT, "behind": id("the review"), "judged": judged}),
    );
    home.owner_at(&table, "tasks.revise", json!({"task": task, "line": null, "objective": null, "intent": null, "limits": null, "read_first": null, "done_means": [LATER_MEANS], "ask_when": null, "priority": null}));
    home.owner_at(&table, "tasks.redo", json!({"task": task, "text": REASON}));
    let again = act(&earlier, "tasks.take", json!({"task": task}))["attempt"].take();
    act(
        &earlier,
        "tasks.give_back",
        json!({"task": task, "attempt": again, "text": HANDED_BACK}),
    );
    home.owner_at(
        &table,
        "tasks.reassign",
        json!({"task": task, "to": next.id}),
    );
    act(&next, "tasks.take", json!({"task": task}));

    let passed = home.file("passed");
    let wrapper = format!(
        "#!/bin/sh\nprintf '%s' \"${{{HANDOFF_VAR}-unset}}\" > '{}'\nexec '{}' \"$@\"\n",
        passed.display(),
        program().display()
    );
    let wrapper = script(home.machine.folder(), "start", &wrapper);
    let (_, this) = concat!(
        module_path!(),
        "::the_native_opening_passes_on_only_a_choice_the_hook_knows"
    )
    .split_once("::")
    .unwrap();
    // The starter's word, the word passed on, and whether the result and the history are shown.
    for (chosen, word, result, history) in [
        (None, "unset", true, false),
        (Some("result"), "result", true, false),
        (Some("none"), "none", false, false),
        (Some("history"), "history", true, true),
        (Some("every word"), "unset", true, false),
    ] {
        let scene = json!({"program": wrapper, "door": home.seats, "key": next.folder, "builder": next.id, "place": home.place.to_string(), "room": room, "table": table.to_string(), "session": format!("native {word} {chosen:?}")});
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", this, "--nocapture"])
            .env(SCENE, scene.to_string());
        child
            .env_remove(HANDOFF_VAR)
            .envs(chosen.map(|word| (HANDOFF_VAR, word)));
        let data = said(child.output().unwrap());
        assert_eq!(std::fs::read_to_string(&passed).unwrap(), word);
        let given = format!("- task {} given to you", text(task));
        assert!(data.contains(&given), "{data}");
        let shown = |words: &str| data.contains(words);
        let tried = [RESULT, REASON, MEANS].map(shown);
        assert_eq!(tried, [result; 3], "{chosen:?}: {data}");
        let rest = [HANDED_BACK, LATER_MEANS].map(shown);
        assert_eq!(rest, [history, false], "{chosen:?}: {data}");
    }
}
