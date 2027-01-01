use crate::laboratory::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::conversation::MessageBody;
use core_pack_api::rows::form;
use core_pack_api::rows::store::RowKey;
use forms_talk::{
    End, MessageKept, PartArgs, PostArgs, Posted, ReadSpanArgs, ReadTurnArgs, SpanRead,
    TurnPlacing, TurnRead,
};
use pack_agent_definitions::forms::{BindArgs, Definition, MadeSeen, SaveArgs, Saved};
use pack_agent_definitions::verbs as defs;
use pack_agent_loop::forms::{
    Cause, Part, Role, RunRef, SeatEnd, SeatRun, WindowAsked, WindowPart, WindowPartName,
};
use pack_agent_loop::steps::{Half, step_key};
use pack_agent_loop::{verbs, words};
use pack_talk::forms::{EditArgs, Edited, SessionCloseArgs, SessionClosed};
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_talk::verbs as talk;
use proofs_host::models::Rows;
use proofs_host::{Build, Steered, Steps, decode, refused};
use std::collections::BTreeSet;

pub fn with_talk(build: Build) -> Build {
    build.with_pack(pack_talk::declaration(), pack_talk::body())
}

pub fn request(room: Id, head: Option<Id>, parts: &[&str]) -> PostArgs {
    PostArgs {
        placing: TurnPlacing {
            room,
            thread: None,
            head,
            answers: None,
            addressed: vec![],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: parts
            .iter()
            .map(|text| PartArgs {
                text: (*text).into(),
                quote: None,
            })
            .collect(),
        end: End::Complete,
        level: None,
    }
}

pub fn post(l: &mut Loop, room: Id, head: Option<Id>, parts: &[&str]) -> Posted {
    l.v.owner_at(talk::TURN_POST, &request(room, head, parts), home())
}

pub fn run(room: Id, posted: &Posted, agent: Id, author: Id) -> SeatRun {
    let key = turn_row_key(room, posted.turn);
    let mut run = woken_by(&key);
    run.agent = agent;
    run.run = RunRef::OfAgent { agent, n: 1 };
    run.wakes[0].cause.kind = key.table;
    run.wakes[0].caused_by = author;
    run
}

pub fn assert_spoken(l: &mut Loop, room: Id, turn: Id, agent: Id) {
    let seen: TurnRead =
        l.v.owner(talk::READ_TURN, &ReadTurnArgs { room, turn }, home());
    let seen = seen.turn.unwrap();
    assert_eq!(seen.row.author, agent);
    assert_eq!(seen.messages.len(), 1);
    assert_eq!(seen.messages[0].text.as_deref(), Some("All done."));
}

pub fn hidden(l: &mut Loop, run: &SeatRun) {
    let asked = WindowAsked { run: run.clone() };
    assert_eq!(
        refused(l.v.owner_answer(verbs::WINDOW, &asked, home())).word,
        words::CAUSE_NOT_SHOWN
    );
}

fn room_fixture() -> (Loop, Steps, Id, Id) {
    let edits = Steps::default();
    let build = Build::default().with_pack(
        pack_talk::declaration(),
        Steered::new(pack_talk::body(), edits.clone()),
    );
    let mut l = Loop::scripted(build, &["rest()"]);
    l.v.never_ask_for_reversible_work();
    let room = l.v.make_room(home(), &[]);
    let owner = l.v.owner_person().0;
    (l, edits, room, owner)
}

#[test]
fn a_resident_sends_only_the_selected_turn_and_its_current_words() {
    const INSTRUCTIONS: &str = "Answer concisely from verified vault facts only.";
    let (mut l, edits, room, owner) = room_fixture();
    let agent = l.v.let_in_agent("Cedar", Some(home())).person.0;
    let fields = Definition {
        name: "Cedar".into(),
        instructions: INSTRUCTIONS.into(),
        seat: Some(pack_agent_loop::PACK),
        ..Definition::default()
    };
    let saved: Saved = l.v.owner(
        defs::SAVE,
        &SaveArgs {
            definition: None,
            after: None,
            fields,
        },
        home(),
    );
    let bind = BindArgs {
        agent,
        definition: saved.made.definition,
        version: saved.made.version,
    };
    let bound: Vec<MadeSeen> = l.v.owner(defs::BIND, &bind, home());
    assert_eq!(bound.len(), 1);

    let old = post(&mut l, room, None, &["EARLIER_SESSION"]);
    let closed: SessionClosed =
        l.v.owner_at(talk::SESSION_CLOSE, &SessionCloseArgs { room }, home());
    assert_eq!(closed.session, Some(old.session));
    let anchor = post(&mut l, room, Some(old.turn), &["FIRST_PREDECESSOR"]);
    let mut partial = request(room, Some(anchor.turn), &["INTERRUPTED"]);
    partial.end = End::Incomplete;
    let incomplete: Posted = l.v.owner_at(talk::TURN_POST, &partial, home());
    hidden(&mut l, &run(room, &incomplete, agent, owner));
    let previous = post(&mut l, room, Some(incomplete.turn), &["DIRECT_PREDECESSOR"]);
    let wake = post(
        &mut l,
        room,
        Some(previous.turn),
        &["Alpha ", "REPLACED", " Gamma"],
    );
    let sibling = post(&mut l, room, Some(anchor.turn), &["SIBLING"]);
    let mut thread = request(room, Some(anchor.turn), &["UNRELATED_THREAD"]);
    thread.placing.thread = Some(anchor.turn);
    let threaded: Posted = l.v.owner_at(talk::TURN_POST, &thread, home());
    let edit = EditArgs {
        turn: wake.turn,
        message_index: Some(1),
        text: "Beta".into(),
    };
    let _: Edited = l.v.owner_at(talk::EDIT, &edit, home());

    let mut active = run(room, &wake, agent, owner);
    let keys: Vec<RowKey> = std::iter::once(turn_row_key(room, wake.turn))
        .chain(
            wake.messages
                .iter()
                .map(|m| message_row_key(room, wake.turn, *m)),
        )
        .collect();
    assert_eq!(keys.len(), 4);
    let calls = l.watch(verbs::WINDOW);
    let win = l.window(&active);
    let calls = calls.try_recv().unwrap();
    assert_eq!(
        calls.turns,
        [wake.turn, anchor.turn].map(|turn| ReadTurnArgs { room, turn })
    );
    assert_eq!(
        calls.spans,
        [ReadSpanArgs {
            room,
            after: anchor.turn,
            through: wake.turn,
            session: Some(wake.session),
            include_forks: false
        }]
    );
    let observed: BTreeSet<_> = [&anchor, &previous, &wake]
        .into_iter()
        .flat_map(|turn| {
            turn.messages
                .iter()
                .map(move |message| message_row_key(room, turn.turn, *message))
        })
        .collect();
    assert_eq!(calls.messages, observed);
    assert_eq!(win.messages[0].role, Role::System);
    let Part::Text { text: system, .. } = &win.messages[0].parts[0] else {
        panic!("system text")
    };
    assert!(system.starts_with(&format!(
        "The instructions of this agent:\n{INSTRUCTIONS}\n\n"
    )));
    assert!(system.contains("room.claim"));
    assert!(!system.contains("rooms.claim"));
    let Part::Text { text, .. } = &win.messages[1].parts[0] else {
        panic!("task text")
    };
    assert_eq!(text, "Task:\nAlpha Beta Gamma");
    for forbidden in [
        "EARLIER_SESSION",
        "FIRST_PREDECESSOR",
        "INTERRUPTED",
        "DIRECT_PREDECESSOR",
        "REPLACED",
        "SIBLING",
        "UNRELATED_THREAD",
    ] {
        assert!(!String::from_utf8_lossy(&bytes(&win.messages)).contains(forbidden));
    }
    let version = pack_agent_definitions::version_key(&saved.made);
    assert_eq!(
        win.parts[0],
        WindowPart {
            part: WindowPartName::Prefix,
            rows: vec![version]
        }
    );
    assert_eq!(
        win.parts[1],
        WindowPart {
            part: WindowPartName::NewTurn,
            rows: keys.clone()
        }
    );

    for row in &keys[1..] {
        let mut from_message = active.clone();
        from_message.wakes[0].cause = Cause {
            kind: row.table.clone(),
            row: row.clone(),
        };
        let shown = l.window(&from_message);
        assert_eq!(shown.messages, win.messages);
        assert_eq!(shown.parts, win.parts);
    }
    for alternative in [old, sibling, threaded] {
        let read: TurnRead = l.v.owner(
            talk::READ_TURN,
            &ReadTurnArgs {
                room,
                turn: alternative.turn,
            },
            home(),
        );
        edits.next(talk::READ_SPAN, move |call| {
            let mut answer = call.answer()?;
            let mut span: SpanRead = decode(&answer.output);
            span.turns.insert(0, read.turn.unwrap());
            answer.output = bytes(&span);
            Ok(answer)
        });
        hidden(&mut l, &active);
    }
    edits.next(talk::READ_TURN, |call| {
        let mut answer = call.answer()?;
        let mut read: TurnRead = decode(&answer.output);
        read.turn.as_mut().unwrap().row.follows = None;
        answer.output = bytes(&read);
        Ok(answer)
    });
    hidden(&mut l, &active);

    assert_eq!(l.drive(&mut active), SeatEnd::Ended);
    let expected = BTreeSet::from_iter(keys);
    for half in [Half::Opened, Half::Closed] {
        assert_eq!(
            l.lineage_written_from(&step_key(&active.id, 0, half)),
            expected
        );
    }
    let sent = l.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(bytes(&sent[0].messages), bytes(&win.messages));
}

#[test]
fn a_message_must_be_shown_and_match_the_stored_order_parent_and_end() {
    let (mut l, edits, room, owner) = room_fixture();
    let posted = post(&mut l, room, None, &["First ", "last"]);
    let active = run(room, &posted, owner, owner);
    let calls = l.watch(verbs::WINDOW);
    let win = l.window(&active);
    let calls = calls.try_recv().unwrap();
    assert_eq!(
        calls.turns,
        [ReadTurnArgs {
            room,
            turn: posted.turn
        }]
    );
    assert!(calls.spans.is_empty());
    let keys = win.parts[1].rows.clone();
    assert_eq!(keys.len(), 3);
    for text in [None, Some("  ")] {
        edits.next(talk::READ_TURN, move |call| {
            let mut answer = call.answer()?;
            let mut read: TurnRead = decode(&answer.output);
            let parts = &mut read.turn.as_mut().unwrap().messages;
            if text.is_none() {
                parts[1].text = None;
            } else {
                for part in parts {
                    part.text = text.map(str::to_owned);
                }
            }
            answer.output = bytes(&read);
            Ok(answer)
        });
        hidden(&mut l, &active);
    }

    // Distort only the loop's view. Talk still returns the genuine, complete turn.
    for fault in ["order", "parent", "end", "missing", "place", "turn place"] {
        let keys = keys.clone();
        l.steps.next(verbs::WINDOW, move |call| {
            let mut view = Rows(
                keys.iter()
                    .map(|k| (k.clone(), call.view.get(k).unwrap()))
                    .collect(),
            );
            let last = &keys[2];
            match fault {
                "missing" => {
                    view.0.remove(last);
                }
                "place" => view.0.get_mut(last).unwrap().place = elsewhere(),
                "turn place" => view.0.get_mut(&keys[0]).unwrap().place = elsewhere(),
                _ => {
                    let row = view.0.get_mut(last).unwrap();
                    let mut stored: MessageBody = row.read_in_form().unwrap();
                    let mut kept: MessageKept = form::decode(&stored.kept).unwrap();
                    match fault {
                        "order" => stored.order += 1,
                        "parent" => kept.parent = None,
                        "end" => kept.end = None,
                        _ => unreachable!(),
                    }
                    stored.kept = form::encode(&kept).unwrap();
                    row.body = form::encode(&stored).unwrap();
                }
            }
            call.answer_over(&view)
        });
        hidden(&mut l, &active);
    }
    assert!(l.sent().is_empty());
}

#[test]
fn multi_speech_run_advances_head_without_forking_wake_turn() {
    use core_pack_api::base::register::{Name, Refusal};
    use proofs_host::openings::overlaid;
    let declaration = pack_talk::declaration();
    let talk = overlaid(&declaration, pack_talk::body(), |_, name, _, _, _, _| {
        (*name == talk::READ_ROOM)
            .then(|| Err(Refusal::new(Name::new("test.no_page"), "no live head")))
    });
    let build = Build::default()
        .with_pack(declaration, talk)
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_javascript(100_000_000);
    let mut l = Loop::scripted(
        build,
        &["```ts\nfinish('one');\n```\nCounting.", "rest()\nDone."],
    );
    l.v.never_ask_for_reversible_work();
    let room = l.v.make_room(home(), &[]);
    let owner = l.v.owner_person().0;
    let wake = post(&mut l, room, None, &["Count."]);
    let mut run = run(room, &wake, owner, owner);
    assert_eq!(l.drive(&mut run), SeatEnd::Ended);
    let mut head = wake.turn;
    for (step, text) in [(0, "Counting."), (1, "Done.")] {
        let turn = l.closed(step).turn.unwrap();
        let page: TurnRead =
            l.v.owner(talk::READ_TURN, &ReadTurnArgs { room, turn }, home());
        let shown = page.turn.unwrap();
        assert_eq!(shown.row.follows, Some(head));
        assert_eq!(shown.messages[0].text.as_deref(), Some(text));
        head = turn;
    }
}
