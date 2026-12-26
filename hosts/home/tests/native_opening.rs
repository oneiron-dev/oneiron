//! One native turn opened through the real start hook: everything the builder is to know, whole and in its order, in
//! a turn of its own session, or no turn to work in.
#[path = "../src/native/opening.rs"]
mod opening;

use opening::{Input, open};
use proofs_host::program::{Home, note, program, script, task, text, with, world};
use serde_json::{Value, json};

const REASON: &str = "  amber 調査\nkeep $HOME and 'quotes'  \nsession: decoy";

#[test]
fn native_opening() {
    let home = Home::with(&["notes", "talk", "tasks"]);
    home.never_ask();
    let builder = home.seat("builder");
    let (place, table) = (home.place.to_string(), world());
    home.member(&builder);
    home.member_at(&builder, &table);
    let room = home.room(&[&builder]);
    home.plans();
    let charter = format!("new charter\\n{}\\ncharter end", "字".repeat(9000)).replace("\\n", "\n");
    let direction = format!("direction begins {} direction end", "木".repeat(8100));
    home.note_by(&builder, "plan", "charter", &charter, &["charter"]);
    home.owner_at(
        &table,
        "notes.create",
        note("plan", "direction", &direction, &["direction"]),
    );
    let rule = home.note("conduct", "Quay", "Signal before docking.", &[]);
    home.owner("notes.approve", json!({"note": rule["note"]}));
    let earlier = with(&task("repair the ledger"), json!({"assignee": builder.id}));
    let earlier = home.owner_at(&table, "tasks.create", earlier)["task"].take();
    let by = |verb: &str, args: Value| {
        proofs_host::program::output(home.call_as(&builder, &table, verb, args))
    };
    let taken = by("tasks.take", json!({ "task": earlier }));
    by(
        "tasks.give_back",
        json!({"task": earlier, "attempt": taken["attempt"], "text": "check the last column"}),
    );

    let input = Input {
        program: &program(),
        door: &home.seats,
        key: &builder.folder,
        builder: text(&builder.id),
        room: text(&room),
        place: &place,
        table: &table.to_string(),
        session: "new-seat",
        instructions: "instructions",
        contract: "contract",
        entries: "entry descriptions",
        notice: Some("notice"),
        reason: REASON,
        brief: "the brief",
        extracts: &["extract B", "extract A"],
        window: 500_000,
        reserve: 4096,
        measure: |system, data| system.len() + data.len(),
    };
    let first = open(&input).unwrap();
    assert_eq!(first.system, "instructions\ncontract");
    let mut rest = first.data.as_str();
    let personal = "Your own note (yours to change; not a rule)";
    for part in [
        "Rules of conduct in force here:",
        "Signal before docking.",
        "Nothing else is a rule here.",
        personal,
        "new charter",
    ] {
        assert_eq!(first.data.matches(part).count(), 1, "{part}");
    }
    let order = [
        "Rules of conduct in force here:",
        "Signal before docking.",
        "Nothing else is a rule here.",
        "direction begins",
        "direction end",
        personal,
        "new charter",
        "charter end",
        "repair the ledger",
        "check the last column",
    ];
    for part in order.into_iter().chain([
        "entry descriptions",
        "notice",
        REASON,
        "the brief",
        "extract B",
        "extract A",
    ]) {
        rest = rest
            .split_once(part)
            .unwrap_or_else(|| panic!("missing or out of order: {part}"))
            .1;
    }
    let turns = home.turns(&room, 5)["turns"].take();
    assert_eq!(
        (
            turns.as_array().unwrap().len(),
            &turns[0]["turn"],
            &turns[0]["end"]
        ),
        (1, &json!(first.turn), &json!("Incomplete"))
    );

    // No second turn for the session; none without a brief, for another builder, over the window, or when the hook
    // opened one for somebody else.
    let decoy = format!(
        "#!/bin/sh\nexec '{}' \"$@\" --session foreign\n",
        program().display()
    );
    let decoy = script(home.machine.folder(), "decoy", &decoy);
    let fails = |change: &dyn Fn(&mut Input<'_>)| {
        let mut input = Input {
            session: "another",
            ..input
        };
        change(&mut input);
        assert!(open(&input).is_err());
    };
    fails(&|input| input.session = "new-seat");
    fails(&|input| input.brief = " ");
    fails(&|input| input.builder = "someone else");
    fails(&|input| input.window = input.reserve);
    let mut foreign = Input {
        session: "decoy",
        ..input
    };
    foreign.program = &decoy;
    assert!(open(&foreign).is_err());
}
