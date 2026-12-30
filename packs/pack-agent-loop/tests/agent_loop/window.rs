//! `loop.window`, the one builder of a run's window: its parts come from rows the act reads, and the seat sends
//! exactly the window it builds.

use crate::laboratory::*;
use core_pack_api::rows::store::RowKey;
use pack_agent_loop::body::run::WIRE_TEACHING;
use pack_agent_loop::body::window::WAKE_GRAMMAR;
use pack_agent_loop::declaration::LANGUAGE_DEFAULT;
use pack_agent_loop::forms::{Message, Part, Role, Window, WindowPartName};
use pack_agent_loop::model_request::{
    framed_console, framed_program, system_prompt, turn_instruction,
};
use pack_agent_loop::steps::{Half, step_key};
use pack_context_board::forms::{PinArgs, Pinned};
use pack_context_board::verbs::PIN_PUT;

const ASKS: &str = "where are the invoices of account 7731";
const KNOWN: &str = "the invoices of account 7731 are kept in the blue folder";

/// Each message as who says it and its words.
fn said(messages: &[Message]) -> Vec<(Role, String)> {
    let words = |message: &Message| match &message.parts[..] {
        [Part::Text { text, .. }] => (message.role, text.clone()),
        other => panic!("one text: {other:?}"),
    };
    messages.iter().map(words).collect()
}

fn parts(window: &Window) -> Vec<(WindowPartName, Vec<RowKey>)> {
    let parts = window.parts.iter();
    parts.map(|part| (part.part, part.rows.clone())).collect()
}

/// The two windows of a run that goes on, word for word, and the board between them: a pin whose reason changed
/// moves nothing but the board's message, so the prefix and the kept steps stay byte for byte what they were.
#[test]
fn board_change_keeps_prefix_and_kept_steps_byte_identical() {
    use WindowPartName::{Board, Log, Memories, NewTurn, Opener, Prefix};
    let mut l = Loop::open(goes_on);
    let memory = l.message("known", KNOWN);
    let cause = l.message("wakes", ASKS);
    let mut run = woken_by(&cause);
    let teaching = format!("{WIRE_TEACHING} Write the program in {LANGUAGE_DEFAULT}.");
    let system = (Role::System, system_prompt(&teaching, WAKE_GRAMMAR, "", ""));
    let user = |text: &str| (Role::User, text.to_string());
    let turn = |n| user(&turn_instruction(n, WIRE_TEACHING));
    let (task, memories) = (
        user(&format!("Task:\n{ASKS}")),
        user(&format!("Memories:\n- {KNOWN}")),
    );
    let step = |n| {
        let healed = "executor LLM response kept wire packaging after healing";
        [
            (Role::Assistant, framed_program("")),
            user(&framed_console(n, "")),
            user(healed),
        ]
    };
    let kept = |run: &pack_agent_loop::forms::SeatRun, n| {
        [Half::Opened, Half::Closed].map(|half| step_key(&run.id, n, half))
    };

    let opening = l.window(&run);
    let wake = user("<turn wake=\"room\" response=\"optional\"/>");
    let expected = [
        system.clone(),
        task.clone(),
        memories.clone(),
        turn(0),
        wake,
    ];
    assert_eq!(said(&opening.messages), expected);
    let woke = (NewTurn, vec![cause.clone()]);
    let known = (Memories, vec![memory]);
    let first = (Prefix, vec![]);
    assert_eq!(
        parts(&opening),
        [first.clone(), woke.clone(), known.clone(), (Opener, vec![])]
    );
    l.drive(&mut run);
    let next = l.window(&run);
    let expected = [&[system, task][..], &step(0), &[memories, turn(1)]].concat();
    assert_eq!(said(&next.messages), expected);
    assert_eq!(
        parts(&next),
        [first, woke, (Log, kept(&run, 0).into()), known]
    );

    let pinned = l.message("pinned", "the quarterly close is on Friday");
    let pin = |l: &mut Loop, reason: &str| {
        let (row, reason) = (pinned.clone(), reason.into());
        let _: Pinned = l.v.owner(PIN_PUT, &PinArgs { row, reason }, home());
        l.window(&run)
    };
    let (before, after) = (pin(&mut l, "the close"), pin(&mut l, "the audit"));
    assert_eq!(parts(&before)[3], (Board, vec![pinned.clone()]));
    assert_eq!(parts(&before), parts(&after));
    let at = 5;
    let (old, new) = (said(&before.messages), said(&after.messages));
    assert!(
        old[at].1.contains("reason=\"the close\"") && new[at].1.contains("reason=\"the audit\"")
    );
    assert_eq!(bytes(&before.messages[..at]), bytes(&after.messages[..at]));
    assert_eq!(before.messages[at + 1..], after.messages[at + 1..]);

    l.drive(&mut run);
    let sent: Vec<_> = l
        .sent()
        .iter()
        .map(|request| bytes(&request.messages))
        .collect();
    assert_eq!(sent, [bytes(&opening.messages), bytes(&after.messages)]);
}

/// A person pins a note, with no word of why: the window of the agent's next call holds the note, and so does the
/// request that is sent.
#[test]
fn the_words_of_a_pinned_note_are_in_the_window_of_the_next_call() {
    let note = "Never open the sluice on a Friday. Ask Mira first, she has the key.";
    let mut l = Loop::open(goes_on);
    let cause = l.message("wakes", ASKS);
    let mut run = woken_by(&cause);
    let (row, reason) = (l.message("pinned", note), String::new());
    let _: Pinned = l.v.owner(PIN_PUT, &PinArgs { row, reason }, home());

    let board = |messages: &[Message]| {
        let mut words = said(messages).into_iter().map(|(_, words)| words);
        words.find(|words| words.contains("PINS")).expect("a board")
    };
    let window = board(&l.window(&run).messages);
    assert!(window.contains(note), "{window}");
    l.drive(&mut run);
    assert_eq!(board(&l.sent()[0].messages), window);
}

/// The opening try journals the step without a preview. The sending try must see even a
/// memory that arrived after the step opened, both on a cold start and with a retained log.
#[test]
fn model_step_peeks_board_and_asks_recall_once_with_identical_digest_and_request() {
    let mut l = Loop::open(goes_on);
    let cause = l.message("wakes", ASKS);
    let mut run = woken_by(&cause);
    let note = "The quarterly close is on Friday";
    let pin = PinArgs {
        row: l.message("pinned", note),
        reason: String::new(),
    };
    let _: Pinned = l.v.owner(PIN_PUT, &pin, home());

    let update = "the invoices of account 7731 are also in the red folder";
    for (step, memory) in [KNOWN, update].into_iter().enumerate() {
        let open = l.watched_try(&mut run);
        assert_eq!((open.peeks, open.asks), (0, 0), "open step {step}");
        assert!(open.requests.is_empty());

        l.message(&format!("memory-{step}"), memory);
        let (opened, digest, full) = l.full_request(&run);
        let send = l.watched_try(&mut run);
        assert_eq!((send.peeks, send.asks), (1, 1), "send step {step}");
        assert_eq!(opened.to_stored(), digest.to_stored(), "step {step}");
        assert_eq!(send.requests, [bytes(&full)], "step {step}");

        let sent = l.sent();
        assert_eq!(sent.len(), step + 1);
        let messages = &sent[step].messages;
        assert_eq!(bytes(messages), bytes(&full.messages));
        let words = said(messages);
        assert!(words.iter().any(|(_, text)| text.contains(note)));
        assert!(words.iter().any(|(_, text)| text.contains(memory)));

        let carry = l.watched_try(&mut run);
        assert_eq!((carry.peeks, carry.asks), (0, 0), "carry step {step}");
        assert!(carry.requests.is_empty());
    }
}
