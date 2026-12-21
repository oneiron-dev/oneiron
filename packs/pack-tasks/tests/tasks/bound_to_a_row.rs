//! A task bound to a row of Memory goes with that row's erase: an ask about a person or an agent (`AskSpec::about`)
//! with that one's erase, a task made from rows (`CreateArgs::written_from`) with the erase of any of them, each
//! with every row of the pack that hangs on it and with the pack's body switched off. A caller's copy of the two
//! forms from before the fields still calls, and a read answers the bytes it answered before.

use super::harness::{HOUR_MS, Tasks, elsewhere, project, task_row, yes_or_no};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::rows::scope::Moment;
use pack_tasks::forms::{AnswerArgs, Answered, AskArgs, AskOption, AskSpec, Asked, Brief, CreateArgs, Created, Decide, DefaultBranch, FinishArgs, KeyedAskArgs, KeyedAsked, Rec, ReportArgs, ReviseArgs, Revised, Role, TaskRef, TaskState};
use pack_tasks::{PACK, verbs, words};
use proofs_host::done;
use serde::Serialize;

/// A caller's copy of `AskSpec` as first published, before `about`.
#[derive(Serialize)]
struct AskSpecBefore {
    what: String,
    options: Vec<AskOption>,
    rec: Option<Rec>,
    who: Vec<Id>,
    need: u16,
    decide: Option<Decide>,
    until: Option<Moment>,
    default: DefaultBranch,
    consult: bool,
}

#[derive(Serialize)]
struct AskArgsBefore {
    task: Option<Id>,
    spec: AskSpecBefore,
}

/// A caller's copy of `CreateArgs` as first published, before `written_from`.
#[derive(Serialize)]
struct CreateArgsBefore {
    line: String,
    role: Role,
    brief: Brief,
    parent: Option<Id>,
    waits_on: Vec<Id>,
    due: Option<Moment>,
    type_ref: Option<Id>,
    assignee: Option<Id>,
    open_to_take: Option<bool>,
    watch: bool,
    origin: Option<Id>,
}

/// A caller's copy of `CreateArgs` as published second, ending at `written_from`, before `caller_key`.
#[derive(Serialize)]
struct CreateArgsBeforeTheKey {
    first: CreateArgsBefore,
    written_from: Vec<core_pack_api::rows::store::RowKey>,
}

/// A caller's copy of `Created` as first published, before `already_stood`.
#[derive(serde::Deserialize)]
struct CreatedBefore {
    task: Id,
    state: TaskState,
}

fn switch_off(tasks: &mut Tasks) {
    done(tasks.vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
}

/// The tables whose stored rows still hold these words, as written or as the hex an entity's field keeps.
fn holding_words(tasks: &mut Tasks, words: &str) -> Vec<String> {
    let mut tables = tasks.holding(words.as_bytes());
    tables.extend(tasks.holding(hex::encode(words.as_bytes()).as_bytes()));
    tables
}

/// The stored rows of the pack's own tables that hang on this task, and its entity when it still holds a body.
fn left_of(tasks: &mut Tasks, task: Id) -> Vec<String> {
    let entity = task_row(task);
    tasks.stored().into_iter().filter(|(key, row)| (key.table.as_str().starts_with("tasks.") && key.key.starts_with(&task.to_stored())) || (key == &entity && !row.body.is_empty())).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect()
}

#[test]
fn an_ask_about_a_person_goes_with_that_persons_erase_with_the_body_switched_off_and_an_ask_about_no_one_stands() {
    // As the pack `call-volume` asks: the Owner is asked about a member. The ask is read where that member's row
    // is read, so the one asked is one who is shown it.
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(project())), tasks.member("Cal", Some(project())));
    let owner: Id = tasks.vault.owner_person().into();
    let until = Some(Moment(tasks.vault.now() + HOUR_MS));
    let spec = AskSpec { about: Some(bea.id), ..yes_or_no("may the plover marsh tally be lifted for her", &[owner], until) };
    let ask = tasks.done::<_, Asked>(None, verbs::ASK, &AskArgs { task: None, spec }).ask;
    let answered: Answered = tasks.done(None, verbs::ANSWER, &AnswerArgs { ask, option: "yes".into(), evidence: Vec::new(), text: None });
    assert_eq!(answered.state, TaskState::Settled, "the ask has its word and its settlement row");
    let about_no_one = tasks.ask_first(None, "shall the reed beds be cut", &[cal.id]);
    assert_eq!(holding_words(&mut tasks, "plover marsh"), ["memory.entity (tasks.task)", "memory.entity (tasks.task)"], "the line, and the form's hex in its field");
    assert_eq!(left_of(&mut tasks, ask).len(), 4, "the entity, its owner fact, the word and the settlement");
    switch_off(&mut tasks);
    tasks.vault.erase(&task_row(bea.id), core_vault::log::log_place());
    let holding = holding_words(&mut tasks, "plover marsh");
    assert!(holding.is_empty(), "rows that still hold the words of the ask about the erased person: {holding:?}");
    let left = left_of(&mut tasks, ask);
    assert!(left.is_empty(), "rows of the ask about the erased person left: {left:?}");
    assert!(!holding_words(&mut tasks, "reed beds").is_empty() && !left_of(&mut tasks, about_no_one).is_empty(), "an ask about no one stands");
}

#[test]
fn a_callers_copy_of_the_ask_and_create_forms_from_before_still_calls_and_a_read_answers_the_bytes_of_before() {
    let mut tasks = Tasks::open();
    let cal = tasks.member("Cal", Some(project()));
    let today = yes_or_no("is the orchard gate mended", &[cal.id], None);
    let before = AskSpecBefore { what: today.what.clone(), options: today.options.clone(), rec: None, who: today.who.clone(), need: 0, decide: Some(Decide::First), until: None, default: DefaultBranch::Hold, consult: false };
    let bytes_before = postcard::to_allocvec(&before).unwrap();
    assert_eq!(postcard::to_allocvec(&today).unwrap(), bytes_before, "an ask about no one is written in the bytes of before");
    let ask = tasks.done::<_, Asked>(None, verbs::ASK, &AskArgsBefore { task: None, spec: before }).ask;
    let seen = tasks.get(None, ask).ask.expect("an ask reads as one");
    assert_eq!(postcard::to_allocvec(&seen.spec).unwrap(), bytes_before, "a read gives the form in the bytes of before");
    let old = CreateArgsBefore { line: "lime the orchard path".into(), role: Role::Task, brief: Brief::default(), parent: None, waits_on: Vec::new(), due: None, type_ref: None, assignee: Some(cal.id), open_to_take: None, watch: false, origin: None };
    let created: Created = tasks.done(None, verbs::CREATE, &old);
    let seen = tasks.get(None, created.task);
    assert_eq!((seen.line.as_str(), seen.assignee, created.state), ("lime the orchard path", Some(cal.id), TaskState::Assigned));
}

#[test]
fn a_task_made_from_a_row_goes_with_that_rows_erase_and_a_source_not_shown_or_over_the_ceiling_is_refused_with_nothing_written() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(project()));
    // A source the caller is not shown: a row at another place. Refused, and nothing is written.
    let hidden: Created = tasks.vault.done_by(None, verbs::CREATE, &CreateArgs::line("the far ledger"), elsewhere());
    let rows = tasks.pack_rows();
    let from_hidden = CreateArgs { written_from: vec![task_row(hidden.task)], ..CreateArgs::line("copy the brass hinges") };
    let refusal = tasks.refused(Some(&bea), verbs::CREATE, &from_hidden);
    assert!(refusal.word.as_str().starts_with("memory.") || refusal.word.as_str().starts_with("gate."), "refused by Memory or the Gate, not by the pack: {}", refusal.word);
    let over = CreateArgs { written_from: vec![task_row(hidden.task); 65], ..CreateArgs::line("from too many rows") };
    assert_eq!(tasks.refused(None, verbs::CREATE, &over).word, words::INPUT_TOO_LARGE);
    assert!(holding_words(&mut tasks, "brass hinges").is_empty() && tasks.pack_rows() == rows, "a refused task writes nothing");
    // A task made from a row the caller is shown, with a brief, a report, a result and a revision.
    let source = tasks.create(None, &CreateArgs::line("the mill wiki"));
    let mut made = CreateArgs { assignee: Some(bea.id), written_from: vec![task_row(source)], ..CreateArgs::line("rewire the sluice gate") };
    made.brief.objective = "every culvert of the tailrace mapped".into();
    let task = tasks.create(None, &made);
    tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task });
    tasks.moved(Some(&bea), verbs::REPORT, &ReportArgs { task, text: "found the penstock".into(), blocked_on: Vec::new() });
    let _: Revised = tasks.done(None, verbs::REVISE, &ReviseArgs { objective: Some("every culvert and the weir mapped".into()), ..ReviseArgs::of(task) });
    tasks.moved(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: None, result: "the wheelhouse drawn whole".into(), behind: None, judged: None });
    let unbound = tasks.create(None, &CreateArgs::line("oil the millstones"));
    switch_off(&mut tasks);
    tasks.vault.erase(&task_row(source), project());
    for words in ["sluice gate", "tailrace", "the weir", "penstock", "wheelhouse"] {
        let holding = holding_words(&mut tasks, words);
        assert!(holding.is_empty(), "rows that still hold \"{words}\" of the task made from the erased row: {holding:?}");
    }
    let left = left_of(&mut tasks, task);
    assert!(left.is_empty(), "rows of the task made from the erased row left: {left:?}");
    assert!(!holding_words(&mut tasks, "millstones").is_empty() && !left_of(&mut tasks, unbound).is_empty(), "a task made from no row stands");
}

/// A CALLER'S KEY on `tasks.create` (asked by the pack `merge-queue`): two creates with one key, from two acts of
/// one maker at one place, make ONE task; the second writes nothing and answers the standing task, saying so at
/// the end of the answer. Another maker's key, or no key, makes another task as before; a key over its ceiling is
/// refused with the ceiling named. A caller's copy of the form from before the key still calls, and a caller's copy
/// of the answer from before `already_stood` reads it.
#[test]
fn a_callers_key_makes_one_task_from_two_acts_and_the_second_create_writes_nothing_and_answers_the_standing_task() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(project()));
    let keyed = |line: &str, key: &[u8]| CreateArgs { caller_key: Some(key.to_vec()), ..CreateArgs::line(line) };
    let first: Created = tasks.done(None, verbs::CREATE, &keyed("settle the conflict on the main line", b"conflict 7"));
    assert!(!first.already_stood, "the first create with the key makes the task");
    let rows_of_the_pack = |tasks: &mut Tasks| tasks.stored().into_iter().filter(|(_, row)| row.kind.as_str().starts_with("tasks.")).count();
    let before = rows_of_the_pack(&mut tasks);
    let again: Created = tasks.done(None, verbs::CREATE, &keyed("settle the conflict again", b"conflict 7"));
    assert_eq!((again.task, again.state, again.already_stood), (first.task, TaskState::Open, true), "the second act with the key answers the standing task and says nothing was made");
    assert_eq!(rows_of_the_pack(&mut tasks), before, "the second create wrote no row of the pack");
    let hers: Created = tasks.done(Some(&bea), verbs::CREATE, &keyed("settle the conflict on the main line", b"conflict 7"));
    assert!(hers.task != first.task && !hers.already_stood, "another maker's key is another task");
    let (one, two) = (tasks.create(None, &CreateArgs::line("no key")), tasks.create(None, &CreateArgs::line("no key")));
    assert!(one != two, "with no key every create makes a task, as before");
    let over = tasks.refused(None, verbs::CREATE, &keyed("too long a key", &[7u8; 257]));
    assert!(over.word == words::INPUT_TOO_LARGE && over.why.contains("256"), "the refusal names the ceiling: {} {}", over.word, over.why);
    // The forms from before the key: the create ending at `written_from`, read by a caller's copy of the answer.
    let first_part = CreateArgsBefore { line: "made by an earlier caller".into(), role: Role::Task, brief: Brief::default(), parent: None, waits_on: Vec::new(), due: None, type_ref: None, assignee: None, open_to_take: None, watch: false, origin: None };
    let old: CreatedBefore = tasks.done(None, verbs::CREATE, &CreateArgsBeforeTheKey { first: first_part, written_from: vec![task_row(first.task)] });
    assert_eq!(old.state, TaskState::Open);
    assert_eq!(tasks.get(None, old.task).task, old.task, "the task the old form made reads back");
}

/// A caller's copy of `AskArgs` as published second, ending at the ask's form, before `caller_key`.
#[derive(Serialize)]
struct AskArgsBeforeTheKey {
    task: Option<Id>,
    spec: AskSpec,
}

/// A caller's copy of `Asked` as first published, before `already_stood`.
#[derive(serde::Deserialize)]
struct AskedBefore {
    ask: Id,
    state: TaskState,
}

/// A CALLER'S KEY on `tasks.ask` (asked by the pack `experiment-loop`): two asks with one key, from two acts of one
/// asker at one place, make ONE ask; the second writes nothing and answers the standing ask, saying so at the end
/// of the answer. The same key by another asker, or at another place, is a second ask; a key over its ceiling is
/// refused with the ceiling named. A caller's copy of the form from before the key (with and without `about`) still
/// calls and makes a new ask each time, and a caller's copy of the answer from before `already_stood` reads it.
#[test]
fn a_callers_key_makes_one_ask_from_two_acts_and_the_second_ask_writes_nothing_and_answers_the_standing_ask() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(project()));
    let keyed = |key: &[u8]| KeyedAskArgs { ask: AskArgs { task: None, spec: yes_or_no("is the run worth a second seed", &[bea.id], None) }, caller_key: Some(key.to_vec()) };
    let first: KeyedAsked = tasks.done(None, verbs::ASK, &keyed(b"run 12"));
    assert!(!first.already_stood, "the first ask with the key makes the ask");
    let rows_of_the_pack = |tasks: &mut Tasks| tasks.stored().into_iter().filter(|(_, row)| row.kind.as_str().starts_with("tasks.")).count();
    let before = rows_of_the_pack(&mut tasks);
    let again: KeyedAsked = tasks.done(None, verbs::ASK, &keyed(b"run 12"));
    assert_eq!((again.asked, again.already_stood), (Asked { ask: first.asked.ask, state: TaskState::Asked }, true), "the second act with the key answers the standing ask and says nothing was made");
    assert_eq!(rows_of_the_pack(&mut tasks), before, "the second ask wrote no row of the pack");
    // A late retry whose `until` has passed is answered with the standing ask, before the checks a new ask needs.
    let late = KeyedAskArgs { ask: AskArgs { task: None, spec: yes_or_no("is the run worth a second seed", &[bea.id], Some(Moment(1))) }, ..keyed(b"run 12") };
    let retried: KeyedAsked = tasks.done(None, verbs::ASK, &late);
    assert_eq!((retried.asked.ask, retried.already_stood), (first.asked.ask, true), "a late retry is answered, not refused");
    // A keyed ask about a person, said twice: one ask.
    let about = |key: &[u8]| KeyedAskArgs { ask: AskArgs { task: None, spec: AskSpec { about: Some(bea.id), ..yes_or_no("is Bea's seed log kept", &[bea.id], None) } }, ..keyed(key) };
    let once: KeyedAsked = tasks.done(None, verbs::ASK, &about(b"log"));
    let twice: KeyedAsked = tasks.done(None, verbs::ASK, &about(b"log"));
    assert_eq!((twice.asked.ask, twice.already_stood), (once.asked.ask, true));
    let hers: KeyedAsked = tasks.done(Some(&bea), verbs::ASK, &keyed(b"run 12"));
    assert!(hers.asked.ask != first.asked.ask && !hers.already_stood, "another asker's key is another ask");
    let there: KeyedAsked = tasks.vault.done_by(None, verbs::ASK, &keyed(b"run 12"), elsewhere());
    assert!(there.asked.ask != first.asked.ask && !there.already_stood, "the same key at another place is another ask");
    let over = tasks.refused(None, verbs::ASK, &keyed(&[7u8; 257]));
    assert!(over.word == words::INPUT_TOO_LARGE && over.why.contains("256"), "the refusal names the ceiling: {} {}", over.word, over.why);
    // The form from before the key: every call makes an ask, read by a caller's copy of the answer.
    let about_bea = AskSpec { about: Some(bea.id), ..yes_or_no("is the seed log kept", &[bea.id], None) };
    for spec in [yes_or_no("is the seed log kept", &[bea.id], None), about_bea] {
        let old = AskArgsBeforeTheKey { task: None, spec };
        let (one, two): (AskedBefore, AskedBefore) = (tasks.done(None, verbs::ASK, &old), tasks.done(None, verbs::ASK, &old));
        assert!(one.ask != two.ask && one.state == TaskState::Asked, "with no key every ask makes an ask, as before");
        assert!(tasks.get(None, one.ask).ask.is_some(), "the ask the old form made reads back");
    }
}
