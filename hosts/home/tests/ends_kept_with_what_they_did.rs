//! When a turn ends silently, the next opening must still account for its work.
use crate::kept::{Desk, told};
use host_node::hook::{CUT, DIED, HARNESS_DIED, NO_WORDS, NOT_KEPT_WHOLE, UNREAD};
use proofs_host::program::with;
use proofs_host::shows;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const NOWHERE: &str = "what you did and said in it is not in the vault";

#[test]
fn an_end_with_no_words_is_complete_with_its_wrote_line_and_no_loss_at_the_next_start() {
    let desk = Desk::new();
    let log = desk.log("session");
    log.asks("water the beans");
    log.uses(json!({"file_path": "beans.md"}));
    for end in [
        json!({"asked": "water the beans", "no_words": true}),
        log.named(json!({"no_words": true})),
        json!({"hook_event_name": "Stop", "last_assistant_message": "", "no_words": true}),
    ] {
        let (_, turn) = desk.start("s", json!({"prompt": "water the beans"}));
        let note = desk.note("s", "The beans are watered");
        let (kept, wrong) = desk.hook("end", "s", end);
        assert!(kept.contains(&turn) && wrong.is_empty(), "{kept} {wrong}");
        let ended = desk.turn(&turn);
        assert_eq!(ended.end, "Complete", "{}", ended.words);
        assert!(ended.says(NO_WORDS), "{}", ended.words);
        assert_eq!(ended.wrote(), BTreeSet::from([note]));
        let shown = desk.next("s");
        assert!(!shown.contains("NOT Complete"), "{shown}");
    }
}

#[test]
fn a_turn_cut_by_the_next_ask_is_closed_at_that_ask_with_its_notes_and_a_later_end_completes_the_second_only()
 {
    for (first, second) in [
        ("count the lamps", "mend the gate"),
        ("go on", "go on"),
        ("", "sweep the hall"),
    ] {
        let desk = Desk::new();
        let (_, cut) = desk.start("s", json!({"prompt": first}));
        let notes = ["one", "two"].map(|title| desk.note("s", title));
        let (shown, open) = desk.start("s", json!({"prompt": second}));
        let closed = desk.turn(&cut);
        closed.cut(&[], &[]);
        assert_eq!(closed.wrote(), BTreeSet::from(notes.clone()));
        let line = told(&shown, &cut).unwrap();
        assert!(line.contains("kept NOT Complete"), "{line}");
        assert!(notes.iter().all(|note| line.contains(note)), "{line}");

        shows!(desk.home.turns(&desk.room, 20)["turns"], [
            {"turn": cut, "end": "Incomplete"},
            {"turn": open, "end": "Incomplete"},
        ]);
        desk.answer("s", second, "it is done");
        let ended = desk.turn(&open);
        ended.complete(&["it is done"], &[]);
        ended.notes(&[]);
        assert_eq!(desk.turn(&cut).words, closed.words);
    }
}

#[test]
fn a_cut_turn_keeps_what_was_said_until_the_cut_from_a_transcript_the_start_may_read() {
    let mut desk = Desk::new();
    let log = desk.log("same words");
    log.asks("go on");
    log.says("an older answer");
    let (_, cut) = desk.start("s", log.named(json!({"prompt": "go on"})));
    log.asks("go on");
    log.says("I looked at the gate");
    log.uses(json!({"file_path": "gate.md"}));
    log.says("its lock is broken");
    let note = desk.note("s", "The lock");
    let (shown, _) = desk.start("s", log.named(json!({"prompt": "go on"})));
    let closed = desk.turn(&cut);
    closed.cut(
        &["I looked at the gate\nits lock is broken"],
        &["an older answer"],
    );
    assert_eq!(closed.wrote(), BTreeSet::from([note]));
    let line = told(&shown, &cut).unwrap();
    assert!(
        line.contains("I looked at the gate its lock is broken"),
        "{line}"
    );

    // The transcript first becomes available at the second start.
    let (log, long) = (desk.log("late"), "One more lamp. ".repeat(40));
    let (_, cut) = desk.start("t", json!({"prompt": "count the lamps"}));
    log.asks("count the lamps");
    log.says(&long);
    log.asks("stop");
    log.says("I stop");
    let (shown, _) = desk.start("t", log.named(json!({"prompt": "stop"})));
    let closed = desk.turn(&cut);
    assert!(closed.words.contains(&long) && !closed.words.contains("I stop"));
    let line = told(&shown, &cut).unwrap();
    assert!(
        line.contains("One more lamp.") && line.contains("talk.read.turn"),
        "{line}"
    );

    // Reconnect after an offline cut. Each turn keeps its own work.
    let log = desk.log("away");
    let (_, cut) = desk.start("u", log.named(json!({"prompt": "sweep the hall"})));
    log.asks("sweep the hall");
    log.says("half of it is swept");
    let before = desk.note("u", "Half the hall");
    desk.home.stop();
    let (_, wrong) = desk.hook("start", "u", log.named(json!({"prompt": "meanwhile"})));
    assert!(!wrong.is_empty());
    log.asks("meanwhile");
    log.says("another turn");
    desk.home.open();
    let after = desk.note("u", "The stairs");
    let kept = desk.answer("u", "meanwhile", "another turn");
    let own = kept.split_whitespace().nth(2).unwrap();
    assert_eq!(desk.turn(own).wrote(), BTreeSet::from([after]));
    desk.start("u", json!({"prompt": "and now"}));
    let closed = desk.turn(&cut);
    closed.cut(&["half of it is swept"], &["another turn"]);
    assert_eq!(closed.wrote(), BTreeSet::from([before]));
}

#[test]
fn an_end_of_a_died_harness_is_kept_not_complete_and_the_next_start_names_its_reason() {
    let desk = Desk::new();
    let log = desk.log("session");
    let refusal = "the provider refused: overloaded";
    for (end, why) in [
        (log.named(json!({"died": refusal})), refusal),
        (json!({"died": 137, "said": "half done"}), "exit code 137"),
    ] {
        let (_, turn) = desk.start("s", log.named(json!({"prompt": "mend the gate"})));
        log.asks("mend the gate");
        log.says("half done");
        let note = desk.note("s", "The hinge");
        let (kept, wrong) = desk.hook("end", "s", with(&end, json!({"asked": "mend the gate"})));
        assert!(
            kept.is_empty() && wrong.contains(HARNESS_DIED),
            "{kept} {wrong}"
        );
        let shown = desk.next("s");
        let line = told(&shown, &turn).unwrap();
        for held in [why, &note, "half done"] {
            assert!(line.contains(held), "{held}: {line}");
        }
        // An end that comes later is a turn of its own.
        desk.answer("s", "mend the gate", "late words");
        let closed = desk.turn(&turn);
        assert_eq!(closed.end, "Incomplete");
        assert!(closed.says(&format!("{DIED}{why}")), "{}", closed.words);
        assert_eq!(closed.words.matches("half done").count(), 1);
        assert!(!closed.words.contains("late words"));
        assert_eq!(closed.wrote(), BTreeSet::from([note]));
    }
}

#[test]
fn a_cut_in_one_session_closes_nothing_of_another_session_of_the_same_key() {
    let desk = Desk::new();
    let (_, beside) = desk.start("t", json!({"prompt": "sweep the hall"}));
    let hall = desk.note("t", "The hall");
    let (_, cut) = desk.start("s", json!({"prompt": "count the lamps"}));
    let (lamps, stairs) = (desk.note("s", "The lamps"), desk.note("t", "The stairs"));
    let (shown, _) = desk.start("s", json!({"prompt": "mend the gate"}));
    assert_eq!(desk.turn(&cut).wrote(), BTreeSet::from([lamps]));
    let open = desk.turn(&beside);
    assert!(open.end == "Incomplete" && !open.says(CUT) && told(&shown, &beside).is_none());
    desk.answer("t", "sweep the hall", "swept");
    let ended = desk.turn(&beside);
    assert_eq!(ended.end, "Complete");
    assert_eq!(ended.wrote(), BTreeSet::from([hall, stairs]));
}

#[test]
fn the_three_fixed_lines_differ_and_not_in_the_vault_is_said_only_where_nothing_is_kept() {
    let desk = Desk::new();
    let fixed = [NO_WORDS, CUT, DIED, UNREAD];
    let mut hows = BTreeSet::new();
    for (end, line) in [
        (json!({"no_words": true}), NO_WORDS),
        (Value::Null, CUT),
        (json!({"died": "it was stopped"}), DIED),
        (json!({"unread": "it was stopped"}), UNREAD),
    ] {
        for writes in [false, true] {
            let (_, turn) = desk.start("s", json!({"prompt": "count the lamps"}));
            let note = writes.then(|| desk.note("s", "The lamps"));
            if end.is_object() {
                desk.hook("end", "s", end.clone());
            }
            let shown = desk.next("s");
            let words = desk.turn(&turn).words;
            assert_eq!(
                fixed.map(|other| words.contains(other)),
                fixed.map(|other| other == line)
            );
            let said = told(&shown, &turn);
            assert_eq!(said.is_none(), line == NO_WORDS, "{shown}");
            let Some(said) = said else { continue };
            assert_eq!(said.contains(NOWHERE), note.is_none(), "{said}");
            assert!(note.is_none_or(|note| said.contains(&note)), "{said}");
            let how = said.split_once("NOT Complete: ").unwrap().1;
            hows.insert(how.split_once(';').unwrap().0.to_owned());
        }
    }
    assert_eq!(hows.len(), 3, "{hows:?}");

    // An opening that asked nothing, and in which nothing was done, is no turn that was lost.
    let (_, passed) = desk.start("t", json!({}));
    assert!(told(&desk.next("t"), &passed).is_none());
}

#[test]
fn a_private_part_of_such_an_end_is_refused_as_for_any_end() {
    let desk = Desk::new();
    let log = desk.log("session");
    let secret = format!("sk-{}", "Ab37".repeat(12));
    // It stands in the reason, or in what was said until the harness died, the turn ended or the next ask cut it.
    for end in [
        json!({"died": format!("refused {secret}")}),
        log.named(json!({"died": 1})),
        log.named(json!({"no_words": true})),
        Value::Null,
    ] {
        let (_, turn) = desk.start("s", log.named(json!({"prompt": "read the key"})));
        log.asks("read the key");
        log.says(&secret);
        let mut shown = String::new();
        if end.is_object() {
            let (said, wrong) = desk.hook("end", "s", end);
            shown = said + &wrong;
        }
        let next = "what comes next";
        shown += &desk.start("s", log.named(json!({"prompt": next}))).0;
        let closed = desk.turn(&turn);
        assert_eq!(closed.end, "Incomplete");
        assert!(
            closed.says(&format!("{UNREAD}{NOT_KEPT_WHOLE}")),
            "{}",
            closed.words
        );
        let line = told(&shown, &turn).unwrap();
        assert!(
            line.contains(NOT_KEPT_WHOLE) && line.contains(NOWHERE),
            "{line}"
        );
        shown += &desk.home.turns(&desk.room, 20).to_string();
        assert!(!shown.contains(&secret), "{shown}");
        desk.answer("s", next, "done");
    }
}
