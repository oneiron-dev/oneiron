//! A native lead answers what woke it: one bounded turn of the installed clock on Oneiron's own seat, its model asked
//! on the named Messages wire for one thing at a time, and ended by the lead's own last reply. And what is left of a
//! turn whose answer is cut off, that is stopped, whose Grant is taken back, that another ends, or whose last answer
//! is lost: nothing of it is made up, and nothing is done twice.

// The installed clock runs turns only on Linux. See clock_unavailable on macOS.
#![cfg(target_os = "linux")]

use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use host_node::hook::utc_text;
use proofs_host::program::{now_ms, read, tagged, text, wait_for};
use proofs_host::seats::native_lead::{
    CHANGED, COMMITTED, LEAD_READS, LEAD_WORKS, NativeLead, OFFER, PAPER,
};
use proofs_host::seats::{at_a_door, passed_on};
use proofs_host::shows;
use serde_json::{Value, json};

/// What was said in a turn after the words that opened it.
fn said(turn: &Value) -> Vec<&str> {
    let messages = turn["messages"].as_array().unwrap();
    let opened = |message: &&Value| message["row"]["end"].is_null();
    let after = messages.iter().skip_while(opened).skip(1);
    after.map(|message| text(&message["text"])).collect()
}

/// The words of the turn's steps in the order they were made, each of which took effect but the last, which ended it.
fn whole(lead: &NativeLead) -> String {
    let steps = lead.steps();
    let (last, before) = steps.split_last().unwrap();
    assert!(last.1["Complete"].is_object(), "{steps:?}");
    assert!(
        before.iter().all(|(_, state)| state["Applied"].is_object()),
        "{steps:?}"
    );
    let steps: Vec<&str> = steps.iter().map(|(step, _)| step.as_str()).collect();
    steps.join(" ")
}

/// The lead's one turn has these words and this end, its mark stands while it is open, and nobody takes it up again.
fn stands(lead: &mut NativeLead, words: &[&str], end: &str) {
    lead.rests(1);
    let turns = lead.turns();
    let [turn] = &turns[..] else {
        panic!("one turn: {turns:?}")
    };
    assert_eq!((said(turn), text(&turn["end"])), (words.to_vec(), end));
    assert_eq!(lead.open_marks(), usize::from(end == "Incomplete"));
}

fn reply(words: &str) -> Value {
    json!({"op": "reply", "text": words})
}

/// A question that reads answer: a pin, a task, a turn, and a note as it once stood and as it stands. The lead is
/// offered what its definition and its Grants both give it, and no more; its reply ends the turn that its start opened,
/// and wakes nobody.
#[test]
fn a_question_is_answered_by_the_leads_reply() {
    let mut lead = NativeLead::open(&[LEAD_READS, "notes.find"]);
    let home = &lead.home;
    let note = home.note("result", "Tides", "High water is at ten.", &[])["note"].take();
    let first = home.owner("notes.brief.view", json!({"note": note}))["note"]["version"].take();
    let words = json!({"note": note, "text": "High water is at nine."});
    home.owner("notes.edit", words);
    let row = RowKey::by_id(TABLE_ENTITY, read(&note));
    let pin = json!({"room": lead.team.room, "row": row, "reason": "for the harbour"});
    home.owner("board.room_pin.put", pin);
    let task = home.task(&home.place, "Paint the buoy", None, json!({}));
    let asked = lead.is_asked("When is high water?");
    lead.starts(json!({}));

    let mut ask = lead.asked();
    assert!(ask.data.contains("When is high water?"), "{}", ask.data);
    let forms = "read_note read_pins read_task read_turn read_pinned say reply";
    assert_eq!(ask.offers().join(" "), forms);
    let document = json!({"entity": note, "fork": null});
    for (act, told) in [
        (json!({"op": "read_pins"}), "for the harbour"),
        (json!({"op": "read_task", "task": task}), "Paint the buoy"),
        (
            json!({"op": "read_turn", "turn": asked}),
            "When is high water?",
        ),
        (
            json!({"op": "read_pinned", "document": document, "at": first}),
            "at ten",
        ),
        (json!({"op": "read_note", "note": note}), "at nine"),
    ] {
        lead.says(act);
        ask = lead.asked();
        assert!(ask.observed().contains(told), "{told}: {}", ask.data);
    }
    lead.says(reply("At nine."));

    let ended = lead.ends(1);
    shows!(ended, {"outcome": "complete", "turn": lead.turns()[0]["turn"]});
    let steps = "model read.1 model read.2 model read.3 model read.4 model read.5 model close";
    assert_eq!(whole(&lead), steps);
    stands(&mut lead, &["At nine."], "Complete");
}

/// All a turn may do, one thing after another: a file as it was committed, a ruling with its day, an approved order
/// that nobody waits for, a word in the room that leaves the turn open, and the reply that ends it.
#[test]
fn a_lead_reads_rules_orders_and_speaks_in_one_turn() {
    let mut lead = NativeLead::open(&[LEAD_READS, LEAD_WORKS]);
    let order = lead.approves("the tide table");
    lead.is_asked("Have the tide table made by the June paper.");
    let today = || utc_text(now_ms() / 1_000)[..10].to_string();
    let began = today();
    lead.starts(json!({"tide-table": order}));

    let ask = lead.asked();
    for form in ["read_file", "rule", "order", "say", "reply"] {
        assert!(ask.offers().contains(&form), "{form}: {}", ask.system);
    }
    lead.says(json!({"op": "read_file", "alias": "papers", "path": PAPER, "commit": lead.commit}));
    let ask = lead.asked();
    let paper = ask.observed();
    assert!(
        paper.contains(COMMITTED) && !paper.contains(CHANGED),
        "{paper}"
    );

    lead.says(json!({"op": "rule", "title": "The tide table", "text": "The June paper stands."}));
    let ask = lead.asked();
    let kept = ask.observed().strip_prefix("the ruling is kept: ");
    let kept: Value = serde_json::from_str(kept.unwrap_or_default()).unwrap();
    let ruling = json!({"note": kept["note"]});
    let ruling = lead.home.owner("notes.brief.view", ruling);
    let day = &text(&ruling["note"]["title"])[..10];
    assert!([began, today()].iter().any(|today| today == day));
    shows!(ruling, {
        "note": {"kind": "decision", "title": format!("{day} The tide table"), "writer": lead.team.lead.id},
        "text": format!("Decided {day}: The June paper stands."),
    });

    lead.says(json!({"op": "order", "name": "tide-table"}));
    let ask = lead.asked();
    let of_ticket = order["ticket"].clone();
    let bound = lead
        .home
        .by(&lead.team.lead, "gpu.order.for_ticket", of_ticket);
    let ticket = text(&order["ticket"]);
    assert!(
        ask.observed()
            .contains(&format!("is accepted: ticket {ticket}")),
        "{}",
        ask.data
    );
    // It is authorized, and the turn goes on before anybody placed it.
    assert!(
        bound["authorised_at"].is_u64() && bound["order"].is_null(),
        "{bound}"
    );

    lead.says(json!({"op": "say", "text": "The table is ordered."}));
    lead.asked();
    let open = &lead.turns()[0];
    assert_eq!(
        (said(open), text(&open["end"]), lead.open_marks()),
        (vec!["The table is ordered."], "Incomplete", 1)
    );
    lead.says(reply("It is made by the June paper."));

    let ended = lead.ends(1);
    shows!(ended, {"outcome": "complete", "turn": open["turn"]});
    assert_eq!(
        whole(&lead),
        "model read.1 model rule model order model say model close"
    );
    let words = ["The table is ordered.", "It is made by the June paper."];
    stands(&mut lead, &words, "Complete");
    // The start's post, the word and the reply: no hook ends the turn once more.
    let calls = lead.home.calls();
    let posts = calls
        .iter()
        .filter(|call| call.verb == "talk.turn.post" && call.is_by(&lead.team.lead.id));
    assert_eq!(posts.count(), 3);
}

/// Prose, a form that is not offered and a reply without words do nothing: the model is told so, and only its whole
/// reply ends the turn.
#[test]
fn only_a_reply_with_words_ends_the_turn() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("Are the moorings fast?");
    lead.starts(json!({}));
    lead.asked();
    let ruling = json!({"op": "rule", "title": "Moorings", "text": "They are fast."});
    for (answer, told) in [
        ("They are fast.".into(), "none of the forms on offer"),
        (ruling.to_string(), "rule is not offered"),
        (reply(" \n").to_string(), "a reply has words"),
    ] {
        lead.answers(&answer);
        let ask = lead.asked();
        assert!(ask.observed().contains(told), "{answer}: {}", ask.data);
        let open = &lead.turns()[0];
        assert_eq!((said(open).len(), text(&open["end"])), (0, "Incomplete"));
    }
    lead.says(reply("They are fast."));
    shows!(lead.ends(1), {"outcome": "complete"});
    stands(&mut lead, &["They are fast."], "Complete");
}

/// A reply that the model had no room to finish is none: not a word of it is said.
#[test]
fn a_clipped_answer_is_no_reply() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("Are the moorings fast?");
    lead.starts(json!({}));
    lead.asked();
    lead.is_cut_off(&reply("They are").to_string());
    shows!(lead.ends(1), {"outcome": "failed", "turn": null});
    assert!(lead.clock().said().contains("is not whole"));
    stands(&mut lead, &[], "Incomplete");
}

/// The Owner's word stops a turn while its model still thinks. What the model says after that is nobody's to say, and
/// his next word does not take the turn up again.
#[test]
fn the_owners_word_stops_a_turn() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("Are the moorings fast?");
    lead.starts(json!({}));
    lead.asked();
    lead.home.wakes("paused");
    shows!(lead.ends(1), {"outcome": "stopped", "turn": null});
    lead.says(reply("They are fast."));
    lead.home.wakes("resumed");
    stands(&mut lead, &[], "Incomplete");
}

/// A Grant taken back under a turn ends what the turn may do, also what the lead's other Grants still give it.
#[test]
fn a_grant_taken_back_parks_the_turn() {
    let mut lead = NativeLead::open(&[LEAD_READS, LEAD_WORKS]);
    lead.is_asked("Rule on the moorings.");
    lead.starts(json!({}));
    lead.asked();
    lead.home.take_back(&lead.grants[1]);
    lead.says(reply("They stay as they are."));
    shows!(lead.ends(1), {"outcome": "failed", "turn": null});
    let said = lead.clock().said();
    assert!(said.contains("leave changed under its turn"), "{said}");
    stands(&mut lead, &[], "Incomplete");
}

/// A turn that was ended by another hand while the model thought is not the lead's to end: its reply is not said.
#[test]
fn a_turn_that_another_ended_is_not_ended_again() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("Are the moorings fast?");
    lead.starts(json!({}));
    lead.asked();
    let (seat, room, open) = (&lead.team.lead, &lead.team.room, &lead.turns()[0]);
    let end = json!({
        "session_id": lead.session(), "asked": "an answer in the room", "said": "Ended by hand.",
    });
    let kept = lead.home.hooked(seat, room, &["end"], end);
    let its = format!("kept turn {}", text(&open["turn"]));
    assert!(kept.starts_with(&its), "{kept}");
    lead.says(reply("They are fast."));
    shows!(lead.ends(1), {"outcome": "failed", "turn": null});
    let turns = lead.turns();
    let words = said(&turns[0]).join("\n");
    assert!(
        words.contains("Ended by hand.") && !words.contains("They are fast."),
        "{words}"
    );
    stands(&mut lead, &said(&turns[0]), "Complete");
}

/// The answer to the last post is lost. Nobody can then tell how the turn ended: its clock says so and goes on, and
/// nobody says its words again. The next clock finds them as they stand.
#[test]
fn a_reply_whose_answer_is_lost_is_said_once() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    lead.is_asked("Are the moorings fast?");
    let (seats, folder) = (lead.home.seats.clone(), lead.home.file("."));
    let mut lost = 0;
    let answer = |request: &Value| {
        let reply = passed_on(&seats, request);
        let call = request["params"]["call"].as_str().unwrap_or_default();
        let last = request["method"] == "call" && call.contains("/close/");
        lost += usize::from(last);
        (!last).then_some(reply)
    };
    at_a_door(&folder, answer, |door| {
        lead.starts_at(door, json!({}));
        lead.asked();
        lead.says(reply("They are fast."));
        shows!(lead.ends(1), {"outcome": "unknown", "turn": null});
        lead.rests(1);
        lead.clock_stops();
    });
    assert_eq!((lost, lead.open_marks()), (1, 1));

    lead.starts(json!({}));
    wait_for("the next clock to take the mark", || {
        (lead.open_marks() == 0).then_some(())
    });
    stands(&mut lead, &["They are fast."], "Complete");
    // The step that nobody can tell of stays as it was, and so does the turn's one end.
    assert_eq!(lead.steps().last(), Some(&("close".into(), Value::Null)));
    assert_eq!(lead.home.clock_events("end").len(), 1);
}

/// A wake that no route can serve is not taken, and the clock says why. It is the same wake that is answered once the
/// Owner's order names an offer.
#[test]
fn a_wake_that_no_route_serves_waits() {
    let mut lead = NativeLead::open(&[LEAD_READS]);
    let roles = |lead: &NativeLead, roles: Value| lead.home.set("model.roles", tagged(&roles));
    roles(&lead, json!({"build.hard": [OFFER]}));
    lead.is_asked("Are the moorings fast?");
    lead.starts(json!({}));
    let why = "native: BeforeTake: lead.hard: the live offers were not shown: model.no_offer";
    let log = lead.home.file("clock.log");
    let says = || std::fs::read_to_string(&log).is_ok_and(|said| said.contains(why));
    lead.clock().until("the reason", || says().then_some(()));
    shows!(lead.home.wake(&lead.team), {"takes": 0});
    assert!(lead.turns().is_empty());

    roles(&lead, json!({"lead.hard": [OFFER]}));
    lead.asked();
    lead.says(reply("They are fast."));
    shows!(lead.ends(1), {"outcome": "complete"});
    stands(&mut lead, &["They are fast."], "Complete");
}
