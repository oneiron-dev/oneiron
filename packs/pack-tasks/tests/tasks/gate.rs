//! Who sees a task and an ask, who may act on them, and what the Owner alone may do.

use crate::laboratory::*;
use core_grant::{Reach, words::MISSING_POWER};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{
    BuildArgs, Frame, LayoutEdit, LayoutEdits, LayoutStaged, Part, WhoFilter,
};
use pack_context_board::verbs::{FRAME_BUILD, FRAME_PEEK, LAYOUT_SET};
use pack_tasks::forms::*;
use pack_tasks::{PACK, keys, verbs, words};
use proofs_host::{Build, refused};

#[test]
fn a_reader_with_no_grant_at_the_project_sees_neither_the_task_nor_its_ask_in_list_or_tree() {
    let (mut t, [bea]) = Tasks::open().with_members(["Bea"]);
    let dan = t.v.let_in("Dan", Some(elsewhere()));
    let task = t.create(None, &CreateArgs::line("prune the tree"));
    let ask = t.ask(question(&["yes"], &[who(&bea)], None, None));
    let list = ListArgs::default();
    let shown = t.list(Some(&bea), &list);
    assert!(shown.contains(&task) && shown.contains(&ask));
    for verb in [verbs::LIST, verbs::TREE] {
        t.refuses(Some(&dan), verb.clone(), &list, MISSING_POWER);
        let there: TasksSeen = t.v.done_by(Some(dan.key), verb, &list, elsewhere());
        assert!(there.tasks.is_empty());
    }
    for hidden in [task, ask] {
        let answer = t.v.call_as(&dan.key, verbs::GET, &of(hidden), elsewhere());
        assert_eq!(refused(answer).word, words::NO_SUCH_TASK);
    }
}

#[test]
fn with_the_key_at_its_default_an_ask_whose_text_asks_for_a_password_is_refused_and_names_the_key_a_member_cannot_switch_the_key_and_the_owner_can()
 {
    let (mut t, [bea]) = Tasks::open().with_members(["Bea"]);
    let mut spec = question(&["yes"], &[who(&bea)], None, None);
    spec.what = "what is the password of the shop's account?".into();
    let args = AskArgs { task: None, spec };
    let refusal = refused(t.v.owner_answer(verbs::ASK, &args, project()));
    assert_eq!(refusal.word, words::ASK_NAMES_A_SECRET);
    assert!(refusal.why.contains(keys::ASK_SECRET_LABEL_GUARD.as_str()));
    let set = Name::new("setting.set");
    t.v.give(Holder::person(bea.person), None, &[set], Reach::Vault);
    let hers = t.v.set(
        Some(bea.key),
        keys::ASK_SECRET_LABEL_GUARD,
        Value::Bool(false),
    );
    assert!(
        matches!(hers, core_gate::CallAnswer::Held { .. }),
        "the Owner is asked: {hers:?}"
    );
    t.v.put_setting(keys::ASK_SECRET_LABEL_GUARD, Value::Bool(false));
    let asked: Asked = t.call(None, verbs::ASK, &args);
    assert_eq!(asked.state, TaskState::Asked);
}

#[test]
fn a_reader_with_no_grant_at_the_project_is_given_no_row_of_the_task_or_its_ask_by_the_boards_section()
 {
    let board = pack_context_board::declaration();
    let build = Build::default().with_pack(board, pack_context_board::body());
    let (mut t, [bea]) = Tasks::of(build).with_members(["Bea"]);
    let dan = t.v.let_in("Dan", None);
    let reader = Holder::person(dan.person);
    t.v.give(reader, None, &[FRAME_PEEK], Reach::Vault);
    let task = t.create(Some(&bea), &given("prune the apple tree", &dan));
    let spec = question(&["yes"], &[who(&bea), who(&dan)], None, None);
    let _: Asked = t.call(Some(&bea), verbs::ASK, &AskArgs { task: None, spec });
    let step = |name: &str, part| BuildArgs {
        run: id("run"),
        step: id(name),
        turn: None,
        part,
        message: (part == Part::Query).then(|| "apple".to_string()),
        budget_tokens: None,
        base: None,
        filler: Some(PACK),
    };
    let ours = |frame: Frame| {
        frame
            .sections
            .into_iter()
            .filter(|s| s.key == PACK.as_str())
    };
    let rows = |frame| ours(frame).flat_map(|section| section.lines);
    let hidden: Frame = t.call(Some(&dan), FRAME_PEEK, &step("hidden", Part::State));
    assert!(!hidden.state_text.contains("apple"));
    assert!(rows(hidden).next().is_none());
    t.v.give(reader, Some(roles::MEMBER), &[], Reach::At(project()));
    let shown: Frame = t.call(Some(&dan), FRAME_PEEK, &step("shown", Part::State));
    let lines: Vec<_> = rows(shown).collect();
    let row = RowKey::by_id(TABLE_ENTITY, task);
    let line = lines
        .iter()
        .find(|line| line.row.as_ref() == Some(&row))
        .unwrap();
    assert!(lines.len() == 2 && line.text.contains("state=\"assigned\""));
    assert!(line.verbs.contains(&verbs::ACCEPT));
    let query: Frame = t.call(Some(&bea), FRAME_BUILD, &step("query", Part::Query));
    let parts: Vec<_> = ours(query).map(|section| section.part).collect();
    assert_eq!(parts, [Part::State]);
    let edit = LayoutEdit::Filter {
        section: PACK.to_string(),
        who: Some(WhoFilter::Group(task)),
        status: Vec::new(),
    };
    let _: LayoutStaged = t.call(Some(&bea), LAYOUT_SET, &LayoutEdits { edits: vec![edit] });
    let by_group: Frame = t.call(Some(&bea), FRAME_BUILD, &step("by group", Part::State));
    assert_eq!(by_group.cut.sections_left_out, [PACK.to_string()]);
}

#[test]
fn the_vaults_owner_may_force_the_cancel_of_a_task_he_did_not_make_and_a_member_who_did_not_make_it_may_not()
 {
    let (mut t, [bea, cal]) = Tasks::open().with_members(["Bea", "Cal"]);
    let task = t.create(Some(&bea), &CreateArgs::line("clear the shed"));
    let args = NoteArgs::new(task, "");
    t.refuses(Some(&cal), verbs::CANCEL, &args, words::NOT_OWNER);
    t.refuses(Some(&cal), verbs::CANCEL_FORCE, &args, MISSING_POWER);
    t.refuses(None, verbs::CANCEL, &args, words::NOT_OWNER);
    t.moves_to(None, verbs::CANCEL_FORCE, &args, TaskState::Cancelled);
}

fn row(line: &str) -> SteerRow {
    let brief = Brief {
        done_means: vec!["true".into()],
        ..Brief::default()
    };
    SteerRow {
        line: line.into(),
        brief,
        waits_on: Vec::new(),
        open_to_take: true,
    }
}

/// The steering of a table is a power of its own that no role holds: it adds, orders, changes, closes and reopens
/// rows its caller did not make. A placement beside what is no open row of the table changes nothing at all.
#[test]
fn a_steering_act_adds_orders_changes_closes_and_reopens_rows_and_a_member_without_the_giving_power_is_refused()
 {
    let (mut t, [bea, cal]) = Tasks::open().with_members(["Bea", "Cal"]);
    let one = t.create(Some(&bea), &open("dig the beds"));
    let two = t.create(Some(&bea), &open("mend the gate"));
    let add_at = |line, to| SteerArgs::AddAt { row: row(line), to };
    let add = add_at("plant", Placing::First);
    for act in [&add, &close(one, "not needed")] {
        t.refuses(Some(&bea), verbs::STEER, act, MISSING_POWER);
    }
    let added = t.steer(&add).task;
    let last = t.steer(&SteerArgs::Add(row("water"))).task;
    let to = Placing::After(two);
    t.steer(&SteerArgs::Order { task: one, to });
    assert_eq!(t.ready(), [added, two, one, last]);
    let mid = t.steer(&add_at("rake", Placing::Before(one))).task;
    assert_eq!(t.ready(), [added, two, mid, one, last]);
    t.steer(&SteerArgs::Change(SteerChange {
        done_means: Some(vec!["bash dig.sh".into()]),
        ..unchanged(one)
    }));
    assert_eq!(t.get(one).brief.unwrap().done_means, ["bash dig.sh"]);
    let revise = ReviseArgs {
        objective: Some("not hers".into()),
        ..ReviseArgs::of(two)
    };
    t.refuses(Some(&cal), verbs::REVISE, &revise, words::NOT_OWNER);

    t.steer(&close(two, "mended by hand"));
    let seen = t.get(two);
    let told = seen.result.unwrap();
    assert_eq!(
        (seen.state, told.text.as_str(), told.attempt),
        (TaskState::Done, "mended by hand", None)
    );
    let again = close(two, "again");
    t.refuses(None, verbs::STEER, &again, words::NOT_IN_THAT_STATE);
    let owner = t.v.owner_person().into();
    let ask = t.ask(question(&["now"], &[owner], None, None));
    let before = (t.ready(), t.stored());
    for (line, to) in [
        ("dig", Placing::Before(id("unknown"))),
        ("dig", Placing::After(two)),
        ("dig", Placing::Before(ask)),
        (" \t", Placing::Before(one)),
    ] {
        let bad = add_at(line, to);
        t.refuses(None, verbs::STEER, &bad, words::INPUT_UNREADABLE);
    }
    assert_eq!((t.ready(), t.stored()), before);
    assert_eq!(t.steer(&reopen(two, "the hinge")).state, TaskState::Open);
    assert_eq!(
        t.ready(),
        [added, two, mid, one, last],
        "it keeps its place"
    );
    t.moves_to(Some(&cal), verbs::TAKE, &of(two), TaskState::Taken);
}

#[test]
fn ordering_in_the_unnumbered_tail_refuses_a_placement_that_id_order_would_undo() {
    let mut t = Tasks::open();
    let mut ids: Vec<_> = (0..257)
        .map(|i| t.create(None, &open(&format!("row {i}"))))
        .collect();
    ids.sort_unstable();
    let ready = ListArgs {
        ready_only: true,
        count: 257,
        ..ListArgs::default()
    };
    let (a, b) = (ids[255], ids[256]);
    let place = |to| SteerArgs::Order { task: b, to };
    let undone = place(Placing::Before(a));
    t.refuses(None, verbs::STEER, &undone, words::INPUT_UNREADABLE);
    assert_eq!(&t.list(None, &ready)[255..], &[a, b]);

    t.steer(&place(Placing::Before(ids[254])));
    assert_eq!(&t.list(None, &ready)[254..], &[b, ids[254], a]);
    t.steer(&place(Placing::First));
    assert_eq!(t.list(None, &ready)[0], b);
}

#[test]
fn a_reopen_and_a_redo_by_one_writer_at_one_moment_keep_their_own_reasons() {
    let mut t = Tasks::open();
    let task = t.create(None, &open("mend the gate"));
    t.steer(&close(task, "hinge fitted"));
    let before = t.v.now();
    t.steer(&reopen(task, "paint it"));
    t.v.machine.at(before);
    t.steer(&close(task, "painted"));
    t.v.machine.at(before);
    t.moved(None, verbs::REDO, &NoteArgs::new(task, "another coat"));

    let results = t.tries(None, task).results;
    let reopened = results[0].set_aside.as_ref().unwrap();
    let redone = results[1].set_aside.as_ref().unwrap();
    assert_eq!((reopened.by, reopened.at), (redone.by, redone.at));
    assert_eq!(reopened.why, "paint it");
    assert_eq!(redone.why, "another coat");
}

#[test]
fn closing_admission_keeps_the_existing_taker_but_refuses_the_next_take() {
    let (mut t, [bea, cal]) = Tasks::open().with_members(["Bea", "Cal"]);
    let task = t.create(None, &CreateArgs::line("dig the bed"));
    let attempt = t.begin(Some(&bea), verbs::TAKE, task);
    let revise = ReviseArgs {
        open_to_take: Some(false),
        ..ReviseArgs::of(task)
    };
    let _: Revised = t.call(None, verbs::REVISE, &revise);
    let seen = t.get(task);
    assert!(!seen.open_to_take);
    assert_eq!(seen.state, TaskState::Taken);
    assert_eq!(seen.holder, Some(who(&bea)));
    assert_eq!(seen.attempt, Some(attempt));

    t.moved(Some(&bea), verbs::GIVE_BACK, &NoteArgs::new(task, "frost"));
    assert_eq!(t.state(task), TaskState::Open);
    t.refuses(Some(&cal), verbs::TAKE, &of(task), words::NOT_ASSIGNEE);

    t.v.put_setting(keys::OPEN_TO_TAKE, Value::Bool(false));
    let next = t.create(None, &CreateArgs::line("turn the compost"));
    t.refuses(Some(&bea), verbs::TAKE, &of(next), words::NOT_ASSIGNEE);
}

#[test]
fn a_whole_vault_archive_and_restore_brings_back_a_settled_ask_with_its_answers_and_its_settlement()
{
    let (mut t, [bea, cal]) = Tasks::open().with_members(["Bea", "Cal"]);
    let readers = [who(&bea), who(&cal)];
    let spec = question(&["yes", "no"], &readers, Some(Decide::First), None);
    let ask = t.ask(spec);
    for (one, option) in [(&bea, "yes"), (&cal, "no")] {
        let _: Answered = t.call(Some(one), verbs::ANSWER, &says(ask, option, vec![], None));
    }
    let before: TaskSeen = t.call(Some(&bea), verbs::GET, &of(ask));
    let words = &before.ask.as_ref().unwrap().words;
    let mut told: Vec<_> = words
        .iter()
        .map(|word| (word.option.as_str(), word.by, word.counted))
        .collect();
    told.sort();
    assert_eq!(told, [("no", who(&cal), false), ("yes", who(&bea), true)]);
    let files = t.v.archive();
    t.v = t.v.restore_on_a_new_machine(files);
    // Her own key is on the device; the restored copy keeps none of the Owner's.
    let after: TaskSeen = t.call(Some(&bea), verbs::GET, &of(ask));
    assert_eq!(after, before);
}
