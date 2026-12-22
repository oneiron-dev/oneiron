//! The sentences of the pack's gate, one test each, named as the sentence: a real, rooted vault on disk, through
//! the base host and the real Gate, by install, call and tick.

use super::harness::{HOUR_MS, Tasks, yes_or_no};
use core_pack_api::base::fingerprint::Id;
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_tasks::forms::{AnswerArgs, Answered, AskArgs, Asked, CreateArgs, Settled, TaskRef, TaskState};
use pack_tasks::{keys, verbs, words};

/// Sentence 5, for `tasks.list`, `tasks.tree` and `tasks.get`. The rows given to `board.section` are read by the
/// same walk (`tasks_here`) through the entry's own view; that entry is reached only through the board's port.
#[test]
fn a_reader_with_no_grant_at_the_project_sees_neither_the_task_nor_its_ask_in_list_or_tree() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let dan = tasks.member("Dan", Some(super::harness::elsewhere()));
    let eve = tasks.member("Eve", None);
    let task = tasks.create(None, &CreateArgs::line("prune the old apple tree"));
    let ask = tasks.ask_first(None, "may the big branch come down?", &[bea.id]);
    let shown: Vec<_> = tasks.list(Some(&bea)).tasks.into_iter().map(|(_, seen)| seen.task).collect();
    assert!(shown.contains(&task) && shown.contains(&ask), "a member of the project is shown both: the check below can fail");
    // In the same place without the power: refused before the body runs.
    for reader in [&dan, &eve] {
        for verb in [verbs::LIST, verbs::TREE] {
            let refusal = proofs_host::refused(tasks.answer(Some(reader), verb.clone(), &pack_tasks::forms::ListArgs::default(), super::harness::project()));
            assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{verb} at the project by one with no Grant there");
        }
    }
    // In another place with the power: nothing of the project is given.
    let there: pack_tasks::forms::TasksSeen = tasks.vault.done_by(Some(dan.key), verbs::LIST, &pack_tasks::forms::ListArgs::default(), super::harness::elsewhere());
    let tree: pack_tasks::forms::TasksSeen = tasks.vault.done_by(Some(dan.key), verbs::TREE, &pack_tasks::forms::TreeArgs::default(), super::harness::elsewhere());
    assert!(there.tasks.is_empty() && tree.tasks.is_empty(), "the list and the tree of another place hold no task of the project");
    for id in [task, ask] {
        let refusal = proofs_host::refused(tasks.answer(Some(&dan), verbs::GET, &TaskRef { task: id }, super::harness::elsewhere()));
        assert_eq!(refusal.word, words::NO_SUCH_TASK, "a task out of reach answers as one that is not there");
    }
}

/// Sentence 8.
#[test]
fn with_the_key_at_its_default_an_ask_whose_text_asks_for_a_password_is_refused_and_names_the_key_a_member_cannot_switch_the_key_and_the_owner_can() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let spec = yes_or_no("what is the password of the seed shop's account?", &[bea.id], Some(Moment(tasks.vault.now() + HOUR_MS)));
    let args = AskArgs { task: None, spec };
    let refusal = tasks.refused(None, verbs::ASK, &args);
    assert_eq!(refusal.word, words::ASK_NAMES_A_SECRET);
    assert!(refusal.why.contains(keys::ASK_SECRET_LABEL_GUARD.as_str()), "the refusal names the key that would let it through: {}", refusal.why);
    // The member is given the power to set Settings at the vault, so that what stops her below is the key's risky
    // mark and nothing else: she changes a normal key of this pack, and not the risky one.
    tasks.vault.give(Holder::person(bea.id), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let normal = tasks.vault.set_signed(Some(bea.key), keys::OPEN_TO_TAKE, Value::Bool(true));
    let taken_up = matches!(normal, CallAnswer::Done { .. } | CallAnswer::Held { .. });
    assert!(taken_up, "a member with the power may change a normal key: {normal:?}");
    let risky = tasks.vault.set(Some(bea.key), keys::ASK_SECRET_LABEL_GUARD, Value::Bool(false));
    let by_member = proofs_host::refused(risky);
    assert_eq!(by_member.word.as_str(), "setting.risky_needs_owner", "the refusal is the risky mark's, not a missing power: {}", by_member.why);
    assert!(by_member.why.contains(keys::ASK_SECRET_LABEL_GUARD.as_str()), "{}", by_member.why);
    assert_eq!(tasks.refused(None, verbs::ASK, &args).word, words::ASK_NAMES_A_SECRET, "the member's try changed nothing");
    let changes_before = tasks.changes_naming(keys::ASK_SECRET_LABEL_GUARD.as_str());
    match tasks.vault.set(None, keys::ASK_SECRET_LABEL_GUARD, Value::Bool(false)) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(tasks.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner changes the risky Setting: {other:?}"),
    }
    let asked: Asked = tasks.done(None, verbs::ASK, &args);
    assert_eq!(asked.state, TaskState::Asked, "with the guard switched off by the Owner the ask goes through");
    assert_eq!(tasks.changes_naming(keys::ASK_SECRET_LABEL_GUARD.as_str()), changes_before + 1, "the Owner's switch leaves one row in the list of changes");
}

/// Sentence 5, for the rows given to `board.section`, against the board pack itself: its `board.frame.build`, with
/// this pack named as the filler, calls this pack's entry through the port at the project, for a reader who is NAMED
/// on both rows, so that this pack's own cuts (the call's place, "the reader's own tasks") pass both and only the
/// Gate's view can hide them. The reader holds the board's power to peek at a frame, GIVEN BY HAND, and no Grant that
/// reads at the project: `board.frame.peek` is the build's own assembly with nothing kept (a kept frame is a write,
/// which the Gate holds for the Owner's word when its writer has no role at the place), and his frame holds no line,
/// no count and no word of the task or its ask. The control is the same reader once he is a member of the project:
/// the same peek shows him both rows. The member who owns both rows is shown them by `board.frame.build`.
#[test]
fn a_reader_with_no_grant_at_the_project_is_given_no_row_of_the_task_or_its_ask_by_the_boards_section() {
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::decls::grant::roles;
    use pack_context_board::forms::{BuildArgs, Frame, LayoutEdit, LayoutEdits, LayoutStaged, Part, WhoFilter};
    use pack_context_board::verbs::{FRAME_BUILD, FRAME_PEEK, LAYOUT_SET};
    let here = super::harness::project;
    let mut tasks = Tasks::open_with_the_board();
    let bea = tasks.member("Bea", Some(here()));
    let dan = tasks.member("Dan", None);
    tasks.vault.give(Holder::person(dan.id), None, &[FRAME_PEEK], core_grant::Reach::Vault);
    let task = tasks.create(Some(&bea), &CreateArgs { assignee: Some(dan.id), ..CreateArgs::line("prune the old apple tree") });
    let ask = tasks.ask_first(Some(&bea), "may the big branch come down?", &[bea.id, dan.id]);
    let step = |name: &str, part: Part| {
        let of = |words: &[&[u8]]| Id::of(Purpose::new("tasks.tests"), words);
        BuildArgs { run: of(&[b"run"]), step: of(&[b"step", name.as_bytes()]), turn: None, part, message: (part == Part::Query).then(|| "apple".to_string()), budget_tokens: None, base: None, filler: Some(pack_tasks::PACK) }
    };
    let both = [super::harness::task_row(task), super::harness::task_row(ask)];
    let ours = |frame: &Frame| frame.sections.iter().filter(|section| section.key == pack_tasks::PACK.as_str()).cloned().collect::<Vec<_>>();
    let rows_of = |frame: &Frame| both.iter().filter(|key| ours(frame).iter().flat_map(|section| &section.lines).any(|line| line.row.as_ref() == Some(*key))).count();
    let total = |frame: &Frame| ours(frame).iter().map(|section| section.total).sum::<u64>();
    // He holds the power to peek at a frame and is named on both rows; the Gate's view gives his act neither.
    let hidden: Frame = tasks.vault.done_by(Some(dan.key), FRAME_PEEK, &step("hidden", Part::State), here());
    assert!(ours(&hidden).is_empty() && hidden.cut.sections_left_out.is_empty(), "no section of this pack, and none left out: the filler answered him nothing: {hidden:?}");
    assert!(!hidden.state_text.contains("apple") && !hidden.state_text.contains("branch"), "no word of either row: {}", hidden.state_text);
    // The owner of both rows, a member of the project, is shown both.
    let owners: Frame = tasks.vault.done_by(Some(bea.key), FRAME_BUILD, &step("owner", Part::State), here());
    assert_eq!((rows_of(&owners), total(&owners)), (2, 2), "the member is shown her task and her ask: {owners:?}");
    assert!(owners.state_text.contains("apple") && owners.state_text.contains("branch"), "{}", owners.state_text);
    // THE CONTROL: the same reader with a member's Grant at the project is shown both rows by the same peek.
    tasks.vault.give(Holder::person(dan.id), Some(roles::MEMBER), &[], core_grant::Reach::At(here()));
    let shown: Frame = tasks.vault.done_by(Some(dan.key), FRAME_PEEK, &step("shown", Part::State), here());
    assert_eq!((rows_of(&shown), total(&shown)), (2, 2), "with the Grant he is shown the task assigned to him and the ask that names him: {shown:?}");
    let line = ours(&shown).into_iter().flat_map(|section| section.lines).find(|line| line.row.as_ref() == Some(&both[0])).expect("the task's line");
    assert!(line.text.contains("state=\"assigned\"") && line.verbs.contains(&verbs::ACCEPT), "a typed row with its state and the verbs he may call: {line:?}");
    // The query part of the frame holds no task: only the state part shows this pack's section.
    let query: Frame = tasks.vault.done_by(Some(bea.key), FRAME_BUILD, &step("query", Part::Query), here());
    assert!(ours(&query).iter().all(|section| section.part == Part::State) && rows_of(&query) == 2, "{query:?}");
    // A filter of the board this pack does not read is refused, never read as "everyone": the board leaves the
    // section out and says so.
    let staged: LayoutStaged = tasks.vault.done_by(Some(bea.key), LAYOUT_SET, &LayoutEdits { edits: vec![LayoutEdit::Filter { section: pack_tasks::PACK.as_str().to_owned(), who: Some(WhoFilter::Group(task)), status: Vec::new() }] }, here());
    assert_eq!(staged.staged, 1);
    let by_group: Frame = tasks.vault.done_by(Some(bea.key), FRAME_BUILD, &step("by-group", Part::State), here());
    assert!(ours(&by_group).is_empty() && by_group.cut.sections_left_out == vec![pack_tasks::PACK.as_str().to_owned()], "{by_group:?}");
}

/// The old rule of `task_verb/cancel_settlement.rs` (FIX 11105): the vault's Owner may force the cancel of a task he
/// did not make. The power is the verb `tasks.cancel.force`, in no role preset; everyone else stays with the owner's
/// own cancel.
#[test]
fn the_vaults_owner_may_force_the_cancel_of_a_task_he_did_not_make_and_a_member_who_did_not_make_it_may_not() {
    use pack_tasks::forms::NoteArgs;
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let task = tasks.create(Some(&bea), &CreateArgs::line("clear the old shed"));
    let args = NoteArgs { task, text: String::new(), attempt: None };
    assert_eq!(tasks.refused(Some(&cal), verbs::CANCEL, &args).word, words::NOT_OWNER, "a member who did not make it does not cancel it");
    assert_eq!(tasks.refused(Some(&cal), verbs::CANCEL_FORCE, &args).word, core_grant::words::MISSING_POWER, "and no role holds the power to force it");
    assert_eq!(tasks.refused(None, verbs::CANCEL, &args).word, words::NOT_OWNER, "the plain cancel stays the task's owner's, also for the vault's Owner");
    assert_eq!(tasks.moved(None, verbs::CANCEL_FORCE, &args).state, TaskState::Cancelled, "the vault's Owner forces it");
    assert_eq!(tasks.get(Some(&bea), task).state, TaskState::Cancelled);
}

/// Row m3-steer-table-inside: THE STEERING OF A TABLE. `tasks.steer` goes under the giving power `tasks.dispatch`
/// (in no role preset): a member is refused it by the Gate on every act; the vault's Owner, who made none of Bea's
/// rows, adds a row, puts it first, changes the done command of a row he did not make, closes it with a reason and
/// reopens it with what is left; the ready list follows the new order; the close's reason is the result under his
/// name; Bea's own revise of a row she does not own stays refused.
#[test]
fn a_steering_act_adds_orders_changes_closes_and_reopens_rows_and_a_member_without_the_giving_power_is_refused() {
    use pack_tasks::forms::{Brief, ListArgs, Placing, ReviseArgs, SteerArgs, SteerChange, SteerRow, Steered, TasksSeen};
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let open = |line: &str| CreateArgs { open_to_take: Some(true), ..CreateArgs::line(line) };
    let (one, two) = (tasks.create(Some(&bea), &open("dig the beds")), tasks.create(Some(&bea), &open("mend the gate")));
    let ready = |tasks: &mut Tasks| tasks.done::<_, TasksSeen>(Some(&cal), verbs::LIST, &ListArgs { ready_only: true, ..ListArgs::default() }).tasks.iter().map(|(_, seen)| seen.task).collect::<Vec<_>>();
    let add = SteerArgs::Add(SteerRow { line: "plant the leeks".into(), brief: Brief { done_means: vec!["true".into()], ..Brief::default() }, waits_on: Vec::new(), open_to_take: true });
    let refused = tasks.refused(Some(&cal), verbs::STEER, &add);
    assert_eq!(refused.word, core_grant::words::MISSING_POWER, "no role holds the steering: {}", refused.why);
    for act in [SteerArgs::Order { task: two, to: Placing::First }, SteerArgs::Close { task: one, reason: "not needed".into() }] {
        assert_eq!(tasks.refused(Some(&bea), verbs::STEER, &act).word, core_grant::words::MISSING_POWER, "the maker of the rows does not steer them either");
    }
    let added: Steered = tasks.done(None, verbs::STEER, &add);
    let seen = tasks.get(None, added.task);
    assert_eq!((seen.state, seen.owner.is_some(), seen.open_to_take), (TaskState::Open, true, true), "the added row stands open to take");
    let first: Steered = tasks.done(None, verbs::STEER, &SteerArgs::Order { task: added.task, to: Placing::First });
    assert_eq!(first.ordered.first(), Some(&(added.task, Some(1))), "the added row is put first: {:?}", first.ordered);
    let _: Steered = tasks.done(None, verbs::STEER, &SteerArgs::Order { task: one, to: Placing::After(two) });
    assert_eq!(ready(&mut tasks), [added.task, two, one], "the ready list follows the steered order");
    let changed: Steered = tasks.done(None, verbs::STEER, &SteerArgs::Change(SteerChange { task: one, line: None, objective: None, done_means: Some(vec!["bash dig.sh".into()]), waits_on: None, open_to_take: None }));
    assert_eq!(changed.task, one);
    assert_eq!(tasks.get(None, one).brief.map(|brief| brief.done_means), Some(vec!["bash dig.sh".to_string()]), "a row Bea made has the Owner's done command");
    let mut own = ReviseArgs::of(two);
    own.objective = Some("not hers to change".into());
    assert_eq!(tasks.refused(Some(&cal), verbs::REVISE, &own).word, words::NOT_OWNER, "tasks.revise stands as it was");
    let closed: Steered = tasks.done(None, verbs::STEER, &SteerArgs::Close { task: two, reason: "the gate was mended by hand".into() });
    assert_eq!(closed.state, TaskState::Done);
    let seen = tasks.get(Some(&cal), two);
    let result = seen.result.expect("a closed row reads its reason");
    assert_eq!((seen.state, result.text.as_str(), result.attempt), (TaskState::Done, "the gate was mended by hand", None));
    assert_eq!(ready(&mut tasks), [added.task, one]);
    assert_eq!(tasks.refused(None, verbs::STEER, &SteerArgs::Close { task: two, reason: "again".into() }).word, words::NOT_IN_THAT_STATE);
    let reopened: Steered = tasks.done(None, verbs::STEER, &SteerArgs::Reopen { task: two, left: "the hinge is left".into() });
    assert_eq!(reopened.state, TaskState::Open, "a reopened row reads open again");
    assert_eq!(tasks.get(Some(&cal), two).state, TaskState::Open);
    assert_eq!(ready(&mut tasks), [added.task, two, one], "the reopened row keeps its place in the order");
    assert_eq!(tasks.moved(Some(&cal), verbs::TAKE, &TaskRef { task: two }).state, TaskState::Taken, "a builder takes the reopened row as it stands");
}

/// Sentence 9, by what the pack's OWN READS answer: `tasks.get` and the ask's read on the restored vault give the
/// state, the settlement, how it settled and both words with their writers and which of them counted, the same as
/// before the archive. (What a read answers is made from the rows' stamps too, so this fails where a restore
/// changed a writer.)
#[test]
fn a_whole_vault_archive_and_restore_brings_back_a_settled_ask_with_its_answers_and_its_settlement() {
    use pack_tasks::forms::TaskSeen;
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let ask = tasks.ask_first(None, "shall the beds be dug this week?", &[bea.id, cal.id]);
    let _: Answered = tasks.done(Some(&bea), verbs::ANSWER, &AnswerArgs { ask, option: "yes".into(), evidence: Vec::new(), text: None });
    let _: Answered = tasks.done(Some(&cal), verbs::ANSWER, &AnswerArgs { ask, option: "no".into(), evidence: Vec::new(), text: None });
    let read = |vault: &mut proofs_host::Vault| {
        // Read by a member with her own key on the device: the restored copy's keystore keeps no key of the Owner's.
        let seen: TaskSeen = vault.done_by(Some(bea.key), verbs::GET, &TaskRef { task: ask }, super::harness::project());
        let asked = seen.ask.expect("an ask reads its form, its words and its settlement");
        let mut said: Vec<(Id, String, bool)> = asked.words.iter().map(|word| (word.by, word.option.clone(), word.counted)).collect();
        said.sort();
        (seen.state, seen.owner, asked.asker, asked.spec, asked.settlement, said)
    };
    let before = read(&mut tasks.vault);
    let mut both_words = vec![(bea.id, "yes".to_string(), true), (cal.id, "no".to_string(), false)];
    both_words.sort();
    assert_eq!((before.0, before.4.clone(), before.5.clone()), (TaskState::Settled, Some(Settled::Decided { option: "yes".into() }), both_words), "what the restore must bring back is read");
    let files = tasks.vault.archive();
    let mut restored = tasks.vault.restore_on_a_new_machine(files);
    assert_eq!(read(&mut restored), before, "the restored vault's own reads answer the settled ask as before: its state, its asker, its form, how it settled, and both words with their writers");
    let listed: pack_tasks::forms::TasksSeen = restored.done_by(Some(cal.key), verbs::LIST, &pack_tasks::forms::ListArgs::default(), super::harness::project());
    assert_eq!(listed.tasks.iter().map(|(_, seen)| (seen.task, seen.state)).collect::<Vec<_>>(), [(ask, TaskState::Settled)], "and the list gives it as settled");
}
