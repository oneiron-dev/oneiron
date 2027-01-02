//! The wake of an edit request on a note, and a room's turn that carries a note: what the model is sent of each, what
//! its program does, and what an erase of the note takes.

use crate::laboratory::*;
use crate::talk::{hidden, request, run as room_run, with_talk};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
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
use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};

const TEXT: &str = "Before it. The fox jumps over the dog. After it.";
const PASSAGE: &str = "The fox jumps over the dog.";
/// The kind of the record that Code Mode keeps of each run.
const CODEMODE_RUN: Name = Name::new("codemode.run");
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

/// The reply that the prompt itself teaches under the line that starts so, with `said` for its words.
fn taught(prompt: &str, under: &str, said: &str) -> String {
    let lines = prompt.lines().skip_while(|line| !line.starts_with(under));
    let reply: Vec<_> = lines.skip(1).take_while(|line| !line.is_empty()).collect();
    assert!(!reply.is_empty(), "no {under} in {prompt}");
    reply.join("\n").replace("...", said)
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
fn a_notes_run_settles_its_request_by_the_reply_its_prompt_teaches_and_enters_no_code_mode() {
    for (mode, under, want) in [
        (EditMode::Direct, "Mode: direct", RequestState::Applied),
        (EditMode::Suggest, "Mode: suggest", RequestState::Suggested),
        (EditMode::Direct, "To explain", RequestState::Answered),
    ] {
        let serve = move |request: &SlotRequest| {
            replies(&taught(&sent_prose(request), under, "A fox jumps."))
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
        assert!(rows.iter().all(|(_, row)| row.kind != CODEMODE_RUN));
        assert!(!l.step_rows().is_empty());
        l.v.erase(&key, home());
        assert!(l.step_rows().is_empty());
    }
}

/// Programs that each make one write, with arguments that would do its work: on another request of the same agent, on
/// its own one, on its own suggestion, on the note and past it.
fn beyond(note: Id, other: Id, suggestion: Id, room: Id) -> Vec<String> {
    let [note, other, suggestion, room] = [note, other, suggestion, room].map(|id| id.to_hex());
    let suggest = concat!(
        "await notes.suggest({ entity: asked.note, at: request.at, offset: request.offset, ",
        "remove: request.len, insert: \"x\", request:",
    );
    let read = |id: &str| {
        format!("const {{ request }} = await notes.edit_request.read({{ request: {id} }});\n")
    };
    let other = format!("\"{other}\"");
    let mut programs = Vec::new();
    for id in [other.as_str(), "asked.request"] {
        programs.extend([
            format!("await notes.edit_request.apply({{ request: {id}, insert: \"x\" }});"),
            format!("await notes.edit_request.answer({{ request: {id}, words: \"x\" }});"),
            format!("{}{suggest} {id} }});", read(id)),
        ]);
    }
    programs.extend([
        format!("await notes.suggestion.withdraw({{ suggestion: \"{suggestion}\" }});"),
        format!("await notes.suggestion.accept({{ suggestion: \"{suggestion}\" }});"),
        format!("await notes.suggestion.reject({{ suggestion: \"{suggestion}\" }});"),
        format!("await notes.edit({{ note: \"{note}\", text: \"taken over\" }});"),
        format!(
            r#"await talk.turn.post({{ placing: {{ room: "{room}", addressed: [] }}, parts: [{{ text: "aloud" }}], end: "Complete" }});"#
        ),
        r#"await codemode.execute({ code: "1" });"#.to_owned(),
    ]);
    let whole = |program| format!("```js\nconst asked = JSON.parse(input);\n{program}\n```");
    programs.into_iter().map(whole).collect()
}

/// A loop whose model sends these replies, one after the other.
fn replying(script: &Arc<Mutex<VecDeque<String>>>) -> Loop {
    let script = Arc::clone(script);
    let serve = move |_: &SlotRequest| replies(&script.lock().unwrap().pop_front().unwrap());
    Loop::build(house(), Box::new(serve), PaidBy::Free, Definitions::Landed)
}

#[test]
fn a_notes_run_settles_no_request_but_its_own_and_its_programs_only_read() {
    for (mode, of_the_other) in [(EditMode::Suggest, "apply"), (EditMode::Direct, "suggest")] {
        let script = Arc::default();
        let mut l = replying(&script);
        let room = l.v.make_room(home(), &[]);
        let agent = l.admit_seat_agent("Cedar");
        let who = Some(agent.key);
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
        // Its own one, so the agent itself could take it back: what stops the program is the wake it runs for.
        let made: SuggestionNamed = l.v.done_by(who, notes::SUGGEST, &args, home());
        let (request, mut run) = asked(&mut l, &key, &agent, mode, "once");
        let (other, _) = asked(&mut l, &key, &agent, mode, "another");

        let programs = beyond(note, other, made.suggestion, room);
        let (own, other_hex) = (["apply", "suggest"], other.to_hex());
        let own = own.into_iter().find(|way| *way != of_the_other).unwrap();
        let forged = [
            format!(r#"{{"{own}": "x", "request": "{other_hex}"}}"#),
            format!(r#"{{"answer": "x", "request": "{other_hex}"}}"#),
            format!(
                r#"{{"{own}": "x", "replaces": "{}"}}"#,
                made.suggestion.to_hex()
            ),
            format!(r#"{{"{of_the_other}": "x"}}"#),
        ];
        let reads = "```js\nconst asked = JSON.parse(input);\n\
            const { selected_text } = await notes.edit_request.read({ request: asked.request });\n\
            const { text } = await notes.brief.view({ note: asked.note });\n\
            const all = await notes.suggestion.list({ note: asked.note, count: 9 });\n\
            finish([selected_text, text, all.length].join(\"|\"));\n```";
        let (refused, not_allowed) = (programs.len() as u64, forged.len() as u64);
        let mut lines = programs;
        lines.extend(forged.iter().map(|said| format!("rest()\n{said}")));
        lines.push("rest()\n{\"answer\": \"no\"".into());
        lines.push(reads.into());
        lines.push("rest()\n{\"answer\": \"no\"}".into());
        let steps = lines.len();
        *script.lock().unwrap() = lines.into();

        // More steps than one drive has tries for.
        let ended = (0..steps * 9)
            .map(|_| l.try_by(who, &mut run))
            .find(|end| !matches!(end, SeatEnd::Parked { .. }));
        assert_eq!(ended, Some(SeatEnd::Ended));
        let sent = l.sent();
        assert_eq!(sent.len(), steps);
        for step in 0..refused {
            let console = l.closed(step).console;
            assert_eq!(console, "gate.runner_import_not_named", "{step}");
        }
        for (step, said) in (refused..).zip(&forged) {
            let closed = l.closed(step);
            assert_eq!(closed.console, "notes.not_allowed", "{said}");
            assert!(closed.acts.is_empty());
            // The model is shown what it sent beside the word for it.
            let next = sent_prose(&sent[step as usize + 1]);
            assert!(next.contains(&format!("rest()\n{said}")), "{next}");
        }
        let cut = refused + not_allowed;
        let told = l.closed(cut).console;
        assert!(
            told.starts_with("the JSON after rest() does not read"),
            "{told}"
        );
        assert_eq!(l.closed(cut + 1).console, format!("{PASSAGE}|{TEXT}|1"));

        let settled = state(&mut l, request);
        assert_eq!(settled.state, RequestState::Answered);
        assert_eq!(settled.answer.as_deref(), Some("no"));
        assert_eq!(state(&mut l, other).state, RequestState::Open);
        assert_eq!(text(&mut l, &key), TEXT);
        let list = SuggestionListArgs {
            note,
            state: None,
            count: 9,
            after: None,
        };
        let all: Vec<NoteSuggestion> = l.v.owner(notes::SUGGESTION_LIST, &list, home());
        let all: Vec<_> = all.iter().map(|row| (row.suggestion, row.state)).collect();
        assert_eq!(all, [(made.suggestion, SuggestionState::Open)]);
        let rows = l.v.rows_and_reopen();
        assert!(rows.iter().all(|(key, _)| key.table != TABLE_TURN));
    }
}

#[test]
fn a_settlement_that_waited_is_made_of_the_note_and_the_request_as_they_stand_then() {
    use pack_agent_loop::forms::{StepEnd, StepPart};
    for answered_first in [false, true] {
        let lines = [
            r#"{"apply": "A fox jumps."}"#,
            r#"{"answer": "It is gone."}"#,
        ];
        let lines = lines.map(|said| format!("rest()\n{said}"));
        let script = Arc::new(Mutex::new(VecDeque::from(lines)));
        let mut l = replying(&script);
        let agent = l.admit_seat_agent("Cedar");
        let who = Some(agent.key);
        let key = write(&mut l, "State", TEXT);
        let (request, mut run) = asked(&mut l, &key, &agent, EditMode::Direct, "once");
        let waits = StepEnd::Waits {
            on: notes::EDIT_REQUEST_APPLY,
        };
        let waiting = |part: &StepPart| matches!(part, StepPart::Closed(c) if c.end == waits);
        let mut tries = 0;
        while !l.step_rows().iter().any(|row| waiting(&row.part)) {
            assert!(matches!(l.try_by(who, &mut run), SeatEnd::Parked { .. }));
            tries += 1;
            assert!(tries < 9);
        }
        let now = TEXT.replace(PASSAGE, "A cat sleeps.");
        if answered_first {
            let args = EditRequestAnswerArgs {
                request,
                words: "By hand.".into(),
            };
            let _: EditRequestNamed = l.v.done_by(who, notes::EDIT_REQUEST_ANSWER, &args, home());
        } else {
            let args = EditArgs {
                note: note_of(&key),
                text: now.clone(),
            };
            let _: Edited = l.v.owner(notes::EDIT, &args, home());
        }
        assert_eq!(l.drive_by(who, &mut run), SeatEnd::Ended);
        let seen = state(&mut l, request);
        assert_eq!(seen.state, RequestState::Answered);
        if answered_first {
            assert_eq!(seen.answer.as_deref(), Some("By hand."));
            assert_eq!((text(&mut l, &key).as_str(), l.sent().len()), (TEXT, 1));
        } else {
            assert_eq!(l.closed(0).console, "notes.suggestion_stale");
            assert_eq!(seen.answer.as_deref(), Some("It is gone."));
            assert_eq!((text(&mut l, &key), l.sent().len()), (now, 2));
        }
    }
}

#[test]
fn a_kept_notes_program_goes_on_only_where_it_was_started_with_its_own_verbs() {
    use core_pack_api::decls::setting::Value;
    use pack_agent_loop::forms::{StepEnd, StepPart};
    use pack_code_mode::forms::{CodeSource, ExecuteInput, RunAnswer, RunState as Ran};
    for widened in [false, true] {
        let serve = |_: &SlotRequest| {
            replies(
                "const asked = JSON.parse(input);\nfinish((await notes.brief.view({ note: asked.note })).text);",
            )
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
