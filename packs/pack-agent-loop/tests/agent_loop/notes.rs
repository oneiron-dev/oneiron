//! The wake of an edit request on a note, and a room's turn that carries a note: what the model is sent of each, what
//! its program does, and what an erase of the note takes.

use crate::laboratory::*;
use crate::talk::{hidden, request, run as room_run, with_talk};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use forms_talk::Posted;
use host_node::{forms::Forms, program::fenced_runner_with_forms};
use pack_agent_loop::forms::{Cause, Message, Part, RunRef, SeatEnd, SeatRun, Window, WindowAsked};
use pack_agent_loop::steps::{Half, step_key};
use pack_agent_loop::{verbs, words};
use pack_model_routing::forms::{PaidBy, SlotRequest};
use pack_notes::forms::*;
use pack_notes::{kinds as note_kinds, verbs as notes};
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_talk::turn_files::PostInput;
use pack_talk::verbs as talk;
use proofs_host::{Build, LetIn, Steered, Steps, decode};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;

const TEXT: &str = "Before it. The fox jumps over the dog. After it.";
const PASSAGE: &str = "The fox jumps over the dog.";
const ASKED: &str = "Say it in fewer words";

fn house() -> Build {
    house_with(&Steps::default())
}

/// [`house`] with the next answers of Code Mode in the hand of `code`.
fn house_with(code: &Steps) -> Build {
    with_talk(Build::default())
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(
            pack_code_mode::declaration(),
            Steered::new(pack_code_mode::body(), code.clone()),
        )
        .opening_with(|opening| {
            opening.forms = vec![pack_code_mode::forms, pack_notes::forms, pack_talk::forms];
            let core = core_gate::tables::core_decl().unwrap();
            let forms = Forms::of(&core, &opening.compiled, &opening.forms);
            opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
        })
}

fn prose(messages: &[Message]) -> String {
    let parts = messages.iter().flat_map(|message| &message.parts);
    let texts = parts.filter_map(|part| match part {
        Part::Text { text, .. } => Some(text.as_str()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join("\n\n")
}

fn sent_prose(request: &SlotRequest) -> String {
    prose(&decode::<Vec<Message>>(&bytes(&request.messages)))
}

/// The program that the prompt itself teaches under the line that starts so, with `said` for its words.
fn taught(prompt: &str, under: &str, said: &str) -> String {
    let lines = prompt.lines().skip_while(|line| !line.starts_with(under));
    let program: Vec<_> = lines.skip(1).take_while(|line| !line.is_empty()).collect();
    assert!(!program.is_empty(), "no {under} in {prompt}");
    program.join("\n").replace("...", said)
}

fn write(l: &mut Loop, title: &str, text: &str) -> RowKey {
    let args: CreateArgs =
        serde_json::from_value(json!({"kind": "observation", "title": title, "text": text}))
            .unwrap();
    let made: Created = l.v.owner(notes::CREATE, &args, home());
    RowKey::by_id(TABLE_ENTITY, made.note)
}

fn note_of(key: &RowKey) -> Id {
    Id::from_stored(&key.key).unwrap()
}

/// The Owner's request about [`PASSAGE`], and the run that its delivery wakes.
fn asked(l: &mut Loop, key: &RowKey, agent: &LetIn, mode: EditMode, once: &str) -> (Id, SeatRun) {
    let note = note_of(key);
    let head: NoteHead = l.v.owner(notes::HEAD_READ, &NoteNamed { note }, home());
    let args = EditRequestArgs {
        note,
        at: head.version,
        offset: TEXT.find(PASSAGE).unwrap(),
        len: PASSAGE.len(),
        addressed: agent.person.0,
        instruction: ASKED.into(),
        mode,
        follows: None,
        once_for: once.into(),
    };
    let made: EditRequestNamed = l.v.owner(notes::EDIT_REQUEST, &args, home());
    let rows = l.v.rows_and_reopen();
    let (row, delivery) = rows
        .iter()
        .filter(|(key, _)| key.table == note_kinds::EDIT_DELIVERY)
        .find(|(_, row)| row.field_in_form::<Id>("request") == Ok(made.request))
        .unwrap();
    let mut run = woken_by(row);
    run.agent = agent.person.0;
    run.run = RunRef::OfAgent {
        agent: run.agent,
        n: 0,
    };
    run.id = id(once);
    run.line = Some(key.clone());
    run.wakes[0].wake = delivery.field_in_form("delivery_id").unwrap();
    run.wakes[0].caused_by = delivery.stamp.who;
    run.wakes[0].cause = Cause {
        kind: note_kinds::EDIT_DELIVERY,
        row: row.clone(),
    };
    (made.request, run)
}

fn state(l: &mut Loop, request: Id) -> EditRequestSeen {
    let args = EditRequestNamed { request };
    let view: EditRequestView = l.v.owner(notes::EDIT_REQUEST_READ, &args, home());
    view.request
}

fn text(l: &mut Loop, key: &RowKey) -> String {
    let note = note_of(key);
    let seen: RelayBriefView = l.v.owner(notes::BRIEF_VIEW, &NoteNamed { note }, home());
    seen.view.text
}

#[test]
fn a_notes_run_settles_its_request_in_the_note_by_the_program_its_prompt_teaches() {
    for (mode, under, want) in [
        (EditMode::Direct, "Mode: direct", RequestState::Applied),
        (EditMode::Suggest, "Mode: suggest", RequestState::Suggested),
        (EditMode::Direct, "To explain", RequestState::Answered),
    ] {
        let serve = move |request: &SlotRequest| {
            let program = taught(&sent_prose(request), under, "A fox jumps.");
            replies(&format!("```ts\n{program}\n```\nSaid to nobody."))
        };
        let mut l = Loop::build(house(), Box::new(serve), PaidBy::Free, Definitions::Landed);
        let agent = l.admit_seat_agent("Cedar");
        let key = write(&mut l, "State", TEXT);
        let (request, mut run) = asked(&mut l, &key, &agent, mode, "once");

        // The window is the agent's own: the Owner's preview of it is none.
        hidden(&mut l, &run);
        let ask = WindowAsked { run: run.clone() };
        let window: Window = l.v.done_by(Some(agent.key), verbs::WINDOW, &ask, home());
        let shown = prose(&window.messages);
        for said in [
            ASKED,
            PASSAGE,
            "Before it.",
            "After it.",
            "<turn wake=\"note\" response=\"optional\"/>",
            under,
        ] {
            assert!(shown.contains(said), "{said} is not in {shown}");
        }
        let delivery = run.wakes[0].wake;
        for hidden in [note_of(&key), request, delivery, run.agent, run.id] {
            assert!(!shown.contains(&hex::encode(&hidden.to_stored())));
        }
        assert!(!shown.contains("edit_delivery"));

        let end = l.drive_by(Some(agent.key), &mut run);
        assert_eq!(end, SeatEnd::Ended, "{:?}", l.closed(0));
        let sent = l.sent();
        assert_eq!(sent.len(), 1, "a settled request asks no model again");
        assert_eq!(sent_prose(&sent[0]), shown);
        let seen = state(&mut l, request);
        assert_eq!(seen.state, want);
        assert_eq!(seen.suggestion.is_some(), want == RequestState::Suggested);
        let now = text(&mut l, &key);
        if want == RequestState::Applied {
            assert_eq!(now, "Before it. A fox jumps. After it.");
        } else {
            assert_eq!(now, TEXT);
        }
        for half in [Half::Opened, Half::Closed] {
            let from = l.lineage_written_from(&step_key(&run.id, 0, half));
            assert_eq!(from, BTreeSet::from([key.clone()]));
        }
        let rows = l.v.rows_and_reopen();
        assert!(rows.iter().all(|(key, _)| key.table != TABLE_TURN));
        l.v.erase(&key, home());
        assert!(l.step_rows().is_empty());
    }
}

/// Programs that each call one verb past a request's own, with arguments that would do its work.
fn beyond(note: Id, suggestion: Id, room: Id) -> Vec<String> {
    let (note, suggestion, room) = (note.to_hex(), suggestion.to_hex(), room.to_hex());
    [
        format!(r#"notes.edit({{ note: "{note}", text: "taken over" }})"#),
        format!(r#"notes.suggestion.accept({{ suggestion: "{suggestion}" }})"#),
        format!(r#"notes.suggestion.reject({{ suggestion: "{suggestion}" }})"#),
        format!(
            r#"talk.turn.post({{ placing: {{ room: "{room}", addressed: [] }}, parts: [{{ text: "aloud" }}], end: "Complete" }})"#
        ),
        r#"codemode.execute({ code: "1" })"#.to_owned(),
    ]
    .map(|call| format!("```js\nawait {call};\n```"))
    .into()
}

#[test]
fn a_notes_program_calls_no_verb_but_the_ones_that_settle_its_request() {
    for (mode, other) in [
        (
            EditMode::Suggest,
            "notes.edit_request.apply({ request: asked.request, insert: \"x\" })",
        ),
        (
            EditMode::Direct,
            "notes.suggest({ entity: asked.note, at: request.at, offset: request.offset, remove: request.len, insert: \"x\" })",
        ),
    ] {
        let program = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let replies_of = Arc::clone(&program);
        let serve = move |_: &SlotRequest| replies(&replies_of.lock().unwrap().remove(0));
        let mut l = Loop::build(house(), Box::new(serve), PaidBy::Free, Definitions::Landed);
        let room = l.v.make_room(home(), &[]);
        let agent = l.admit_seat_agent("Cedar");
        let key = write(&mut l, "State", TEXT);
        let note = note_of(&key);
        let head: NoteHead = l.v.owner(notes::HEAD_READ, &NoteNamed { note }, home());
        let args = SuggestArgs {
            entity: note,
            at: head.version,
            offset: 0,
            remove: 6,
            insert: "After".into(),
            request: None,
            reason: None,
            replaces: None,
        };
        let made: SuggestionNamed = l.v.owner(notes::SUGGEST, &args, home());
        // The agent itself may do all of it: what stops the program is the wake it runs for.
        let (request, mut run) = asked(&mut l, &key, &agent, mode, "once");
        let other = format!(
            "```js\nconst asked = JSON.parse(input);\nconst {{ request }} = await notes.edit_request.read({{ request: asked.request }});\nawait {other};\n```"
        );
        let answer = "```js\nconst asked = JSON.parse(input);\nawait notes.edit_request.answer({ request: asked.request, words: \"no\" });\n```";
        let mut programs = beyond(note, made.suggestion, room);
        programs.push(other);
        let refused = programs.len() as u64;
        programs.push(answer.to_owned());
        *program.lock().unwrap() = programs;
        // More steps than one drive has tries for.
        let ended = (0..90)
            .map(|_| l.try_by(Some(agent.key), &mut run))
            .find(|end| !matches!(end, SeatEnd::Parked { .. }));
        assert_eq!(ended, Some(SeatEnd::Ended));
        for step in 0..refused {
            assert_eq!(
                l.closed(step).console,
                "gate.runner_import_not_named",
                "{step}"
            );
        }
        assert_eq!(state(&mut l, request).state, RequestState::Answered);
        assert_eq!(text(&mut l, &key), TEXT);
        let list = SuggestionListArgs {
            note,
            state: None,
            count: 9,
        };
        let all: Vec<NoteSuggestion> = l.v.owner(notes::SUGGESTION_LIST, &list, home());
        assert_eq!(
            all.iter().map(|row| row.state).collect::<Vec<_>>(),
            [SuggestionState::Open]
        );
        assert!(
            l.v.rows_and_reopen()
                .iter()
                .all(|(key, _)| key.table != TABLE_TURN)
        );
    }
}

#[test]
fn a_kept_notes_program_goes_on_only_where_it_was_started_with_its_own_verbs() {
    use core_pack_api::decls::setting::Value;
    use pack_agent_loop::forms::{StepEnd, StepPart};
    use pack_code_mode::forms::{CodeSource, ExecuteInput, RunAnswer, RunState as Ran};
    for widened in [false, true] {
        let serve = move |request: &SlotRequest| {
            let program = taught(&sent_prose(request), "Mode: direct", "A fox jumps.");
            replies(&format!("```ts\n{program}\n```"))
        };
        let code = Steps::default();
        let mut l = Loop::build(
            house_with(&code),
            Box::new(serve),
            PaidBy::Free,
            Definitions::Landed,
        );
        let agent = l.admit_seat_agent("Cedar");
        let who = Some(agent.key);
        let key = write(&mut l, "State", TEXT);
        let (request, mut run) = asked(&mut l, &key, &agent, EditMode::Direct, "once");
        l.v.put_setting(pack_code_mode::keys::OUTSIDE_CODE_REVIEW, Value::Bool(true));
        if widened {
            // A run of the same agent that was started with another verb: the step keeps that one's name for its own.
            let args = ExecuteInput {
                code: "await notes.edit({});".into(),
                input: vec![],
                imports: vec![notes::EDIT],
                source: CodeSource::Outside {
                    origin: "elsewhere".into(),
                },
                framed: vec![],
                language: pack_code_mode::typed_prepare::ProgramLanguage::TypeScript,
                model_ids: true,
            };
            let wide: RunAnswer =
                l.v.done_by(who, pack_code_mode::verbs::EXECUTE, &args, home());
            assert_eq!(wide.state, Ran::AwaitingReview);
            code.next(pack_code_mode::verbs::EXECUTE, move |call| {
                let mut answer = call.answer()?;
                let mut ran: RunAnswer = decode(&answer.output);
                ran.run = wide.run;
                answer.output = bytes(&ran);
                Ok(answer)
            });
        }
        // Until the program waits for its review.
        for _ in 0..24 {
            l.try_by(who, &mut run);
            let parts = l.step_rows().into_iter().map(|row| row.part);
            let mut ran =
                parts.filter(|part| matches!(part, StepPart::Closed(c) if !c.acts.is_empty()));
            if ran.next().is_some() {
                break;
            }
        }
        let closed = l.closed(0);
        assert!(matches!(closed.end, StepEnd::Waits { .. }), "{closed:?}");
        l.v.put_setting(
            pack_code_mode::keys::OUTSIDE_CODE_REVIEW,
            Value::Bool(false),
        );
        let ends: Vec<_> = (0..6).map(|_| l.try_by(who, &mut run)).collect();
        assert_eq!(state(&mut l, request).state, RequestState::Open);
        assert_eq!(text(&mut l, &key), TEXT);
        let end = l.closed(0).end;
        if widened {
            assert_eq!(end, StepEnd::NotCarried);
            let word = words::PROGRAM_NOT_CARRIED;
            assert!(ends.contains(&SeatEnd::Failed { word }), "{ends:?}");
        } else {
            // Code Mode is asked to go on with it, and keeps it until a reviewer's yes, which none can give yet (G171).
            let on = pack_code_mode::words::REVIEW_NEEDED;
            assert_eq!(end, StepEnd::Waits { on });
            assert!(
                ends.iter().all(|end| matches!(end, SeatEnd::Parked { .. })),
                "{ends:?}"
            );
        }
    }
}

#[test]
fn no_model_is_asked_for_a_request_that_does_not_wait_for_this_agent() {
    let mut l = Loop::scripted(house(), &["rest()"]);
    let agent = l.admit_seat_agent("Cedar");
    let other = l.admit_seat_agent("Birch");
    let who = Some(agent.key);
    let key = write(&mut l, "State", TEXT);
    let another = write(&mut l, "Another", TEXT);
    let (request, good) = asked(&mut l, &key, &agent, EditMode::Direct, "one");

    let mut unnamed = good.clone();
    unnamed.line = None;
    let failed = |word| SeatEnd::Failed { word };
    assert_eq!(l.try_by(who, &mut unnamed), failed(words::NO_SOURCE));
    let mut elsewhere = good.clone();
    elsewhere.line = Some(another);
    let mut forged = good.clone();
    forged.wakes[0].cause.row = key.clone();
    for run in [&mut elsewhere, &mut forged] {
        let end = l.try_by(who, run);
        assert!(matches!(end, SeatEnd::Failed { .. }), "{end:?}");
    }
    let mut of_another = good.clone();
    let not_shown = failed(words::CAUSE_NOT_SHOWN);
    assert_eq!(l.try_by(Some(other.key), &mut of_another), not_shown);

    // Answered after the first step was opened and before its request left: nothing is sent.
    let mut run = good;
    assert!(matches!(l.try_by(who, &mut run), SeatEnd::Parked { .. }));
    let args = EditRequestAnswerArgs {
        request,
        words: "It is short.".into(),
    };
    let _: EditRequestNamed = l.v.done_by(who, notes::EDIT_REQUEST_ANSWER, &args, home());
    assert_eq!(l.drive_by(who, &mut run), not_shown);

    // An archive closes what is open.
    let (_, mut run) = asked(&mut l, &key, &agent, EditMode::Direct, "two");
    let named = NoteNamed {
        note: note_of(&key),
    };
    let _: NoteState = l.v.owner(notes::ARCHIVE, &named, home());
    assert_eq!(l.drive_by(who, &mut run), not_shown);
    assert!(l.sent().is_empty());
}

fn post(l: &mut Loop, room: Id, head: Option<Id>, said: &[&str], notes: &[&RowKey]) -> Posted {
    let mut input = serde_json::to_value(request(room, head, said)).unwrap();
    let parts = input["parts"].as_array_mut().unwrap();
    parts.extend(
        notes
            .iter()
            .map(|key| json!({"note": {"note": note_of(key)}})),
    );
    let input: PostInput = serde_json::from_value(input).unwrap();
    l.v.owner_at(talk::TURN_POST, &input, home())
}

#[test]
fn a_turns_notes_reach_the_model_by_their_titles_and_only_those_it_is_shown() {
    const LINE: &str = "[Attached note (observation): Winter plan]";
    let mut l = Loop::scripted(house(), &["rest()", "rest()"]);
    l.v.never_ask_for_reversible_work();
    let room = l.v.make_room(home(), &[]);
    let owner = l.v.owner_person().0;
    let plan = write(&mut l, "Winter\nplan", TEXT);
    let gone = write(&mut l, "Gone", TEXT);
    let alone = post(&mut l, room, None, &[], &[&plan, &gone, &plan]);
    let worded = post(&mut l, room, Some(alone.turn), &["Look at this"], &[&plan]);
    let only_gone = post(&mut l, room, Some(worded.turn), &[], &[&gone]);
    l.v.erase(&gone, home());
    let mut runs = [&alone, &worded].map(|posted| room_run(room, posted, owner, owner));
    (runs[0].id, runs[1].id) = (id("alone"), id("worded"));
    hidden(&mut l, &room_run(room, &only_gone, owner, owner));

    let sources = |posted: &Posted| {
        let messages = posted.messages.iter();
        let messages = messages.map(|message| message_row_key(room, posted.turn, *message));
        BTreeSet::from_iter(messages.chain([turn_row_key(room, posted.turn)]))
    };
    let [first, second] = &mut runs;
    for (run, posted, task) in [
        (first, &alone, format!("Task:\n{LINE}")),
        (second, &worded, format!("Task:\nLook at this\n{LINE}")),
    ] {
        let window = l.window(run);
        assert_eq!(prose(&window.messages[1..2]), task);
        let shown = prose(&window.messages);
        for hidden in ["Gone", "withheld", "erased", "jumps"] {
            assert!(
                !shown.to_lowercase().contains(&hidden.to_lowercase()),
                "{shown}"
            );
        }
        assert!(!shown.contains(&hex::encode(&plan.key)));
        assert_eq!(l.drive(run), SeatEnd::Ended);
        let from = l.lineage_written_from(&step_key(&run.id, 0, Half::Closed));
        let mut expected = sources(posted);
        expected.insert(plan.clone());
        assert_eq!(from, expected);
    }
    assert_eq!(l.sent().len(), 2);

    // Withheld from everybody: a turn of words is its words, and one of notes alone wakes nobody.
    let named = NoteNamed {
        note: note_of(&plan),
    };
    let _: NoteState = l.v.owner(notes::ARCHIVE, &named, home());
    hidden(&mut l, &runs[0]);
    (runs[1].id, runs[1].landed) = (id("again"), 0);
    let window = l.window(&runs[1]);
    assert_eq!(prose(&window.messages[1..2]), "Task:\nLook at this");

    assert!(!l.step_rows().is_empty());
    l.v.erase(&plan, home());
    assert!(l.step_rows().is_empty());
}
