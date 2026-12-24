//! A native lead whose answers are programs. One ask of its model reads what a question takes, rules, orders what the
//! operator approved, speaks and ends the turn, each act by calls of its own through the Gate. And what is left of a
//! program whose call is refused or waits, that replies twice or late, or that is none: nothing of it is made up, and
//! nothing is done twice. A lead that does one act a step is `lead_reply`'s.
#![cfg(target_os = "linux")]

#[path = "../src/inference.rs"]
mod inference;
#[allow(dead_code)]
#[path = "../src/native/mod.rs"]
mod native;

use core_gate::Ports;
use core_pack_api::runner::IMPORT_NOT_NAMED;
use host_home::linked;
use pack_code_mode::kinds::RUN;
use proofs_host::program::{in_a_home_of_its_own, read, text, wait_for};
use proofs_host::seats::native_lead::{
    COMMITTED, LEAD_PROGRAMS, LEAD_READS, LEAD_WORKS, Line, NativeLead, PAPER, Serving,
};
use proofs_host::shows;
use serde_json::{Value, json};

/// A noon that is over, its day, and the day after it.
const NOON: u64 = 1_749_124_800_000;
const DAY: &str = "2025-06-05";
const NEXT_DAY: &str = "2025-06-06";

/// A lead that may do all of it, and the order that the operator approved as `tide-table`.
fn with_an_order() -> (NativeLead, Value) {
    let lead = NativeLead::of(Line::Program, &[LEAD_READS, LEAD_PROGRAMS, LEAD_WORKS]);
    let order = lead.approves("the tide table");
    (lead, order)
}

/// The test `name` with a lead that may rule, in a house whose clock stands at [`NOON`] until the test moves it. The
/// test's process serves it as `oneiron` does, and is its own: the log that the host writes stays off the test's line.
fn at_noon(name: &str, test: impl FnOnce(NativeLead)) {
    fn ports(ports: &mut Ports) {
        inference::configure_ports(ports);
        native::ports::configure_ports(ports);
    }
    in_a_home_of_its_own(module_path!(), name, |_| {
        let oneiron = Serving {
            linked: linked::linked,
            ports,
            quote: native::ports::quote,
        };
        let grants = [LEAD_READS, LEAD_PROGRAMS, LEAD_WORKS];
        test(NativeLead::here(Line::Program, &grants, oneiron, NOON));
    });
}

/// The words of the steps of the lead's turns, in the order they were made.
fn steps(lead: &NativeLead) -> String {
    let words: Vec<String> = lead.steps().into_iter().map(|(word, _)| word).collect();
    words.join(" ")
}

/// Calls of a program by their verbs: these were done, and these others ended so.
fn calls(done: &str, others: &[(&str, &str)]) -> Vec<(String, String)> {
    let done = done.split_whitespace().map(|verb| (verb, "Applied"));
    let all = done.chain(others.iter().copied());
    let all = all.map(|(verb, end)| (verb.into(), end.into()));
    let mut all: Vec<(String, String)> = all.collect();
    all.sort();
    all
}

/// The lead's notes of this kind, as a list shows them.
fn notes(lead: &NativeLead, kind: &str) -> Vec<Value> {
    let mut notes: Vec<Value> = read(&lead.home.owner("notes.list", json!({"kind": kind})));
    notes.retain(|note| note["writer"] == lead.team.lead.id);
    notes
}

/// Those of them that are the request of this order.
fn requests(lead: &NativeLead, order: &Value) -> Vec<Value> {
    let title = format!("request job: ticket:{}", text(&order["ticket"]));
    let mut notes = notes(lead, "observation");
    notes.retain(|note| note["title"] == title);
    notes
}

/// The lead's rulings in the order of their days: the title of each, and its text.
fn rulings(lead: &NativeLead) -> Vec<(String, String)> {
    let shown = |ruling: &Value| {
        let note = json!({"note": ruling["note"]});
        let whole = lead.home.owner("notes.brief.view", note);
        (text(&ruling["title"]).into(), text(&whole["text"]).into())
    };
    let mut rulings: Vec<_> = notes(lead, "decision").iter().map(shown).collect();
    rulings.sort();
    rulings
}

/// The ruling on the tide table, and what it is kept as on this day.
const RULING: &str = "await rule('The tide table', 'The June paper stands.');";
fn ruled(day: &str) -> (String, String) {
    let text = format!("Decided {day}: The June paper stands.");
    (format!("{day} The tide table"), text)
}

/// What the lead's programs left in the vault: how many receipts of theirs, and how many runs that it keeps.
fn runs(lead: &NativeLead) -> (usize, usize) {
    let receipts = lead.home.receipts().into_iter();
    let ran = receipts.filter(|call| call["verb"] == "codemode.execute");
    let rows = wait_for("the rows", || lead.home.machine.rows_so_far());
    let kept = rows.iter().filter(|(_, row)| row.kind == RUN);
    (ran.count(), kept.count())
}

/// A question that a note, a pin, a task and a turn answer. A lead that does one act a step asks its model six times for
/// the reads and the reply. A program does as much, and looks for the note itself, in one ask: each of its calls has a
/// receipt. It is offered all that a lead can do but an order, for none is approved.
#[test]
fn a_question_takes_one_ask_where_it_took_six() {
    let asks = |lead: &NativeLead| steps(lead).matches("model").count();
    let mut lead = NativeLead::open(&[LEAD_READS]);
    let tide = lead.is_asked_of_the_tide();
    let document = json!({"entity": tide["note"], "fork": null});
    lead.starts(json!({}));
    for act in [
        json!({"op": "read_pins"}),
        json!({"op": "read_task", "task": tide["task"]}),
        json!({"op": "read_turn", "turn": tide["asked"]}),
        json!({"op": "read_pinned", "document": document, "at": tide["first"]}),
        json!({"op": "read_note", "note": tide["note"]}),
        json!({"op": "reply", "text": "At nine."}),
    ] {
        lead.asked();
        lead.says(act);
    }
    shows!(lead.ends(1), {"outcome": "complete"});
    assert_eq!(asks(&lead), 6);

    let all = [LEAD_READS, LEAD_WORKS, LEAD_PROGRAMS, "notes.find"];
    let mut lead = NativeLead::of(Line::Program, &all);
    let tide = lead.is_asked_of_the_tide();
    lead.starts(json!({}));
    let acts =
        "find_notes read_note read_pins read_task read_turn read_pinned read_file rule say reply";
    assert_eq!(lead.asked().functions().join(" "), acts);
    lead.answers(&format!(
        r#"const {{ first, task, asked }} = {tide};
const [found] = await find_notes("tides");
const {{ note }} = found.note;
for (const [seen, words] of [
    [await read_pins(), "for the harbour"],
    [await read_task(task), "Paint the buoy"],
    [await read_turn(asked), "When is high water?"],
    [await read_pinned({{ entity: note, fork: null }}, first), "at ten"],
    [await read_note(note), "at nine"],
]) if (!JSON.stringify(seen).includes(words)) throw new Error(`no ${{words}}`);
await reply("At nine.");"#
    ));
    shows!(lead.ends(1), {"outcome": "complete", "turn": lead.turns()[0]["turn"]});
    assert_eq!((asks(&lead), &steps(&lead)[..]), (1, "model program close"));
    let reads = "board.room_pin.read memory.read_document_at notes.brief.view notes.find \
        talk.read.turn tasks.get";
    let reply = "talk.read.room talk.turn.post";
    assert_eq!(lead.called(2), calls(&format!("{reads} {reply}"), &[]));
    lead.has_said(&["At nine."], "Complete");
    lead.rests(1);
    assert_eq!(lead.open_marks(), 0);
}

/// One program reads a file as it was committed, the room's pins and a task, keeps a ruling with its day, gives an
/// approved order, says a word and ends the turn. The order answers at once: nobody has placed it.
#[test]
fn one_program_reads_rules_orders_and_speaks() {
    let (mut lead, order) = with_an_order();
    lead.is_asked("Have the tide table made by the June paper.");
    lead.starts(json!({"tide-table": order}));
    let ask = lead.asked();
    let all = "read_note read_pins read_task read_turn read_pinned read_file rule order say reply";
    assert_eq!(ask.functions().join(" "), all);
    assert!(ask.system.contains("The approved orders: tide-table."));
    lead.answers(&format!(
        r#"const paper = await read_file("papers", "{PAPER}", "{}");
if (!JSON.stringify(paper).includes("{COMMITTED}")) throw new Error("another paper");
await read_pins();
await read_task("{}");
await rule("The tide table", "The June paper stands.");
const given = await order("tide-table");
await say(`request ${{given.request}}, order ${{given.order}}`);
await reply("It is made by the June paper.");"#,
        lead.commit,
        text(&order["target"]["task"]),
    ));
    shows!(lead.ends(1), {"outcome": "complete"});
    assert_eq!(steps(&lead), "model program close");
    let reads = "program.file_read board.room_pin.read tasks.get";
    let works = "notes.create gpu.order.approved notes.create gpu.order.submit";
    let words = "talk.read.room talk.turn.post talk.read.room talk.turn.post";
    let done = [reads, works, words].join(" ");
    assert_eq!(lead.called(2), calls(&done, &[]));

    let home = &lead.home;
    let bound = home.by(
        &lead.team.lead,
        "gpu.order.for_ticket",
        order["ticket"].clone(),
    );
    assert!(bound["authorised_at"].is_u64());
    let requests = requests(&lead, &order);
    let [request] = &requests[..] else {
        panic!("one request: {requests:?}")
    };
    let ordered = format!("request {}, order null", text(&request["note"]));
    lead.has_said(&[&ordered, "It is made by the June paper."], "Complete");
    assert_eq!(rulings(&lead), [ruled(&lead.day(2))]);
}

/// The day of a ruling is that of the act that made it, as the vault has it: here a day that the test sets.
#[test]
fn a_ruling_by_program_carries_the_day_of_its_act() {
    let name = "a_ruling_by_program_carries_the_day_of_its_act";
    at_noon(name, |mut lead| {
        lead.is_asked("Which paper is the tide table made by?");
        lead.starts(json!({}));
        lead.asked();
        lead.answers(&format!("{RULING}\nawait reply('By the June paper.');"));
        shows!(lead.ends(1), {"outcome": "complete"});
        assert_eq!(lead.day(2), DAY);
        assert_eq!(rulings(&lead), [ruled(DAY)]);
    });
}

/// One ruling made by two programs of one day is one note, the one that stands; made again on the next day, another.
#[test]
fn the_same_ruling_on_two_days_is_two_notes_and_twice_on_one_day_is_one() {
    let name = "the_same_ruling_on_two_days_is_two_notes_and_twice_on_one_day_is_one";
    at_noon(name, |mut lead| {
        lead.is_asked("Rule on the tide table.");
        lead.starts(json!({}));
        lead.asked();
        lead.answers(&format!("{RULING}\nawait say('It is ruled.');"));
        lead.asked();
        lead.answers(&format!("{RULING}\nawait reply('It stands.');"));
        shows!(lead.ends(1), {"outcome": "complete"});
        assert_eq!(rulings(&lead), [ruled(DAY)]);

        lead.home.machine.later(86_400_000);
        lead.is_asked("Is it so today?");
        lead.asked();
        lead.answers(&format!("{RULING}\nawait reply('It is ruled again.');"));
        shows!(lead.ends(2), {"outcome": "complete"});
        assert_eq!(rulings(&lead), [ruled(DAY), ruled(NEXT_DAY)]);
    });
}

/// What no Grant gives and what nobody approved is refused with a word that the program may catch, and it goes on. One
/// it lets go ends it there: nothing behind that is done, and the next ask is told which call it was and what stands.
#[test]
fn a_refused_act_is_the_programs_to_catch() {
    let (mut lead, order) = with_an_order();
    lead.home.take_back(&lead.grants[2]);
    lead.is_asked("Rule on the moorings.");
    lead.starts(json!({"tide-table": order}));
    let ask = lead.asked();
    let given = "read_note read_pins read_task read_turn read_pinned say reply";
    assert_eq!(ask.functions().join(" "), given);
    lead.answers(
        r#"const words = [];
for (const act of [() => rule("Moorings", "They hold."), () => order("another-table")])
    await act().catch((e) => words.push(e instanceof Denied ? e.word : `${e}`));
await say(words.join(" "));
await rule("Moorings", "They hold.");
await say("They hold.");"#,
    );
    let ask = lead.asked();
    let told = ask.observed();
    assert!(told.starts_with("the program stopped"), "{told}");
    let (_, stands) = told.split_once("talk.turn.post: answered").expect(told);
    assert!(
        stands.ends_with("notes.create: refused: grant.missing_power"),
        "{told}"
    );
    let refused = "grant.missing_power gpu.order_not_approved";
    lead.has_said(&[refused], "Incomplete");
    let refusals = ["notes.create", "gpu.order.approved", "notes.create"];
    let refusals = refusals.map(|verb| (verb, "Refused"));
    assert_eq!(
        lead.called(2),
        calls("talk.read.room talk.turn.post", &refusals)
    );
    lead.answers(r#"await reply("Another is to rule.");"#);
    shows!(lead.ends(1), {"outcome": "complete"});
    lead.has_said(&[refused, "Another is to rule."], "Complete");
}

/// Whatever a program calls, it can order what the operator approved and nothing else: the verb that takes a name finds
/// no other order, and the one that takes an order of its caller's own is handed to no program, though a Grant gives it.
#[test]
fn a_program_can_order_nothing_else() {
    let (mut lead, order) = with_an_order();
    let home = &lead.home;
    let own = home.ticket(&lead.team, "another table", 8_000, |_, _| {});
    lead.is_asked("Have another table made.");
    lead.starts(json!({"tide-table": order}));
    lead.asked();
    let another = json!({"name": "another-table", "request": order["ticket"]});
    lead.answers(&format!(
        r#"const call = globalThis.__callVerb;
const told = await call("gpu.order.submit", {another}).catch((e) => e);
await say(told.word);
await call("gpu.order.authorize", {own});"#
    ));
    let ask = lead.asked();
    let (told, stopped) = (ask.observed(), "the program stopped (calls: 3): ");
    assert!(
        told.starts_with(&format!("{stopped}{IMPORT_NOT_NAMED}")),
        "{told}"
    );
    lead.has_said(&["gpu.order_not_approved"], "Incomplete");
    let refused = [("gpu.order.submit", "Refused")];
    assert_eq!(
        lead.called(2),
        calls("talk.read.room talk.turn.post", &refused)
    );
    lead.answers(r#"await reply("Nothing is ordered.");"#);
    shows!(lead.ends(1), {"outcome": "complete"});
    assert!(requests(&lead, &order).is_empty());
}

/// An act that waits for the Owner's yes answers the program at once with `Held`, and what goes on is the program.
#[test]
fn a_held_act_is_the_programs_to_catch() {
    let (mut lead, order) = with_an_order();
    lead.orders_ask_first();
    lead.is_asked("Have the tide table made.");
    lead.starts(json!({"tide-table": order}));
    lead.asked();
    lead.answers(
        r#"const held = await order("tide-table").catch((e) => e);
await reply(`${held instanceof Held}, ${held instanceof Denied}: it waits`);"#,
    );
    shows!(lead.ends(1), {"outcome": "complete"});
    lead.has_said(&["true, false: it waits"], "Complete");
    let done = "gpu.order.approved notes.create talk.read.room talk.turn.post";
    assert_eq!(lead.called(2), calls(done, &[("gpu.order.submit", "Held")]));
}

/// One it lets go ends the program and parks the turn as it stands. When the Owner said yes, the next wake may even
/// send the very same program: the ruling, the request and the order that stand are the ones it finds.
#[test]
fn a_turn_that_waits_is_parked_and_nothing_is_made_twice() {
    let (mut lead, order) = with_an_order();
    lead.orders_ask_first();
    lead.is_asked("Have the tide table made.");
    lead.starts(json!({"tide-table": order}));
    let program = r#"await rule("The tide table", "The June paper stands.");
await order("tide-table");
await reply("It is ordered.");"#;
    lead.asked();
    lead.answers(program);
    shows!(lead.ends(1), {"outcome": "failed", "turn": null});
    let said = lead.clock().said();
    assert!(
        said.contains("on a call that waits for the Owner's yes"),
        "{said}"
    );
    lead.has_said(&[], "Incomplete");
    lead.rests(1);
    assert_eq!(
        (steps(&lead), lead.open_marks()),
        ("model program".into(), 1)
    );

    lead.home.confirm_the_open_ask();
    lead.is_asked("Is it ordered?");
    lead.asked();
    lead.answers(program);
    shows!(lead.ends(2), {"outcome": "complete"});
    lead.has_said(&["It is ordered."], "Complete");
    let made = (
        notes(&lead, "decision").len(),
        requests(&lead, &order).len(),
    );
    assert_eq!(made, (1, 1));
    let receipts = lead.home.receipts().into_iter();
    let submitted =
        receipts.filter(|call| call["verb"] == "gpu.order.submit" && call["end"] == "Applied");
    assert_eq!(submitted.count(), 1);
}

/// One reply ends the turn. A second is refused to the program, and nobody posts it.
#[test]
fn a_second_reply_is_refused() {
    let mut lead = NativeLead::of(Line::Program, &[LEAD_READS, LEAD_PROGRAMS]);
    lead.is_asked("When is high water?");
    lead.starts(json!({}));
    lead.asked();
    lead.answers("await reply('At nine.');\nawait reply('At ten.');");
    shows!(lead.ends(1), {"outcome": "complete", "turn": lead.turns()[0]["turn"]});
    lead.has_said(&["At nine."], "Complete");
    let done = "talk.read.room talk.turn.post talk.read.room";
    let refused = [("talk.turn.post", "Refused")];
    assert_eq!(lead.called(2), calls(done, &refused));
    lead.rests(1);
    assert_eq!(lead.open_marks(), 0);
}

/// A turn that another hand ended while the model thought is not the lead's to end: its program is not run.
#[test]
fn a_turn_that_another_ended_is_not_ended_again() {
    let mut lead = NativeLead::of(Line::Program, &[LEAD_READS, LEAD_PROGRAMS]);
    lead.is_asked("When is high water?");
    lead.starts(json!({}));
    lead.asked();
    let before = runs(&lead);
    lead.is_ended_by_hand("Ended by hand.");
    lead.answers("await reply('At nine.');");
    shows!(lead.ends(1), {"outcome": "failed", "turn": null});
    let turns = lead.turns();
    let words = turns[0]["messages"].to_string();
    assert!(words.contains("Ended by hand.") && !words.contains("At nine."));
    assert_eq!((runs(&lead), steps(&lead)), (before, "model".into()));
}

/// A reply that is not a program and nothing else starts nothing: the vault never hears of it, the room stays as it is,
/// and the next ask is told why. What a program has not is said above every ask.
#[test]
fn a_reply_that_is_no_program_starts_nothing() {
    let mut lead = NativeLead::of(Line::Program, &[LEAD_READS, LEAD_PROGRAMS]);
    lead.is_asked("When is high water?");
    lead.starts(json!({}));
    let ask = lead.asked();
    assert!(ask.system.contains("no TextDecoder, no Node, no DOM"));
    let before = runs(&lead);
    for (reply, why) in [
        (
            r#"<tool_call>{"name": "read_pins"}</tool_call>"#,
            "it is markup",
        ),
        (r#"<tool_call>{"name": "read_pins"}"#, "it is markup"),
        (
            "Here:\n```ts\nawait reply('At nine.');\n```\nThat is all.",
            "a fence in it",
        ),
        (r#"{"op":"read_pins"}"#, "it is JSON"),
        ("High water is at nine.", "syntax error"),
        ("const reply = 'At nine.';", "already been declared"),
    ] {
        lead.answers(reply);
        let ask = lead.asked();
        let told = ask.observed();
        assert!(
            told.contains("nothing was run") && told.contains(why),
            "{reply}: {told}"
        );
    }
    assert_eq!(runs(&lead), before);
    lead.has_said(&[], "Incomplete");
    lead.answers("await reply('At nine.');");
    shows!(lead.ends(1), {"outcome": "complete"});
    lead.has_said(&["At nine."], "Complete");
}

/// Where the definition says so, one fenced block is the program and any word around it makes the reply none. What a
/// program hands back starts nothing: a lead's acts are its calls. One that the definition does not name is refused
/// though a Grant gives it.
#[test]
fn one_fenced_block_runs_and_what_it_hands_back_starts_nothing() {
    let grants = [LEAD_READS, LEAD_PROGRAMS, "notes.find"];
    let mut lead = NativeLead::of(Line::FencedProgram, &grants);
    lead.is_asked("When is high water?");
    lead.starts(json!({}));
    let ask = lead.asked();
    assert!(!ask.functions().contains(&"find_notes"));
    let before = runs(&lead);
    let block = |program: &str| format!("```ts\n{program}\n```");
    let reply = "await reply('At nine.');";
    for around in [
        format!("Here it is:\n{}", block(reply)),
        format!("{}\nThat is all.", block(reply)),
        reply.into(),
    ] {
        lead.answers(&around);
        let ask = lead.asked();
        assert!(ask.observed().contains("nothing was run"), "{}", ask.data);
    }
    assert_eq!(runs(&lead), before);

    lead.answers(&block(
        r#"const { word } = await find_notes("tides").catch((e) => e);
finish([{ op: "say", text: word }, { op: "reply", text: "At ten." }]);"#,
    ));
    let ask = lead.asked();
    assert!(ask.data.contains("native.not_offered"), "{}", ask.data);
    let told = ask.observed();
    assert!(
        told.contains("acts are calls") && told.contains("started nothing"),
        "{told}"
    );
    lead.has_said(&[], "Incomplete");
    lead.answers(&block(reply));
    shows!(lead.ends(1), {"outcome": "complete"});
    lead.has_said(&["At nine."], "Complete");
}

/// The wake of a lead that may run no program waits, and the clock says why: it is answered once a Grant lets it.
#[test]
fn a_lead_that_may_run_no_program_is_not_woken() {
    let mut lead = NativeLead::of(Line::Program, &[LEAD_READS]);
    lead.is_asked("When is high water?");
    lead.starts(json!({}));
    let log = lead.home.file("clock.log");
    let why = "native: BeforeTake: the lead may run no program";
    let says = || std::fs::read_to_string(&log).is_ok_and(|said| said.contains(why));
    lead.clock().until("the reason", || says().then_some(()));
    shows!(lead.home.wake(&lead.team), {"takes": 0});
    lead.home
        .grant_of(&lead.team.lead, LEAD_PROGRAMS, json!({}));
    lead.asked();
    lead.answers("await reply('At nine.');");
    shows!(lead.ends(1), {"outcome": "complete"});
}
