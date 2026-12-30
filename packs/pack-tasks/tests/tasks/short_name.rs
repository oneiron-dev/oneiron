//! A task's short name: kept trimmed from `tasks.create`, set again, kept or taken away by `tasks.steer`, and given by
//! `tasks.get`, `tasks.list` and `tasks.tree`. A caller that names none, in any form from before, is answered as before.

use crate::laboratory::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::store::{Row, RowKey};
use pack_tasks::forms::*;
use pack_tasks::{PACK, verbs, words};
use proofs_host::{LetIn, done};
use serde::Serialize;
use std::collections::BTreeMap;

const NAME: &str = "Search hit head version";

/// The create of a task with this short name, as the caller wrote it.
fn named(create: CreateArgs, short_name: &str) -> ReviewedCreateArgs {
    ReviewedCreateArgs {
        short_name: Some(short_name.into()),
        ..create.into()
    }
}

/// A steering change of nothing yet.
fn unchanged(task: Id) -> SteerChange {
    SteerChange {
        task,
        line: None,
        objective: None,
        done_means: None,
        waits_on: None,
        open_to_take: None,
        short_name: None,
    }
}

/// A steering change of nothing but the short name (`None`: of nothing at all).
fn renamed(task: Id, short_name: Option<&str>) -> SteerArgs {
    SteerArgs::Change(SteerChange {
        short_name: short_name.map(String::from),
        ..unchanged(task)
    })
}

/// The short name the task's row holds, as Memory keeps it.
fn stored(t: &mut Tasks, task: Id) -> Option<String> {
    let key = RowKey::by_id(TABLE_ENTITY, task);
    let rows = t.v.rows_and_reopen();
    let (_, row) = rows.iter().find(|(at, _)| *at == key).expect("the task's row");
    let body: EntityBody = row.read().expect("an entity");
    body.fields.get("short_name").cloned()
}

/// The rows of the tasks and of their entities.
fn written(t: &mut Tasks) -> Vec<(RowKey, Row)> {
    let mut rows = t.v.rows_and_reopen();
    rows.retain(|(key, _)| key.table == TABLE_ENTITY || key.table.is_under(&PACK));
    rows
}

/// What `tasks.get` answers: its bytes, and the task and what is said after it, as a reader of both reads them.
fn got(t: &mut Tasks, who: Option<&LetIn>, task: Id) -> (Vec<u8>, TaskSeen, TaskReview) {
    let answer = match who {
        Some(who) => t.v.call_as(&who.key, verbs::GET, &of(task), project()),
        None => t.v.owner_answer(verbs::GET, &of(task), project()),
    };
    let output = done(answer, &verbs::GET).0;
    let (seen, review) = postcard::from_bytes(&output).expect("the answer reads");
    (output, seen, review)
}

/// A page of `tasks.list` or `tasks.tree`, and its bytes.
fn page(t: &mut Tasks, verb: Name, args: &impl Serialize) -> (Vec<u8>, ListSeen) {
    let output = done(t.v.owner_answer(verb.clone(), args, project()), &verb).0;
    let page = postcard::from_bytes(&output).expect("the page reads");
    (output, page)
}

/// The short names a page gives, which stand in the page's order.
#[track_caller]
fn short_names(page: &ListSeen) -> BTreeMap<Id, String> {
    let order: Vec<Id> = page.tasks.iter().map(|(_, seen)| seen.task).collect();
    let at = |task: &Id| order.iter().position(|one| one == task).expect("a task of the page");
    let given: Vec<usize> = page.short_names.iter().map(|named| at(&named.task)).collect();
    assert!(given.is_sorted(), "in the page's order: {given:?}");
    page.short_names.iter().map(|named| (named.task, named.short_name.clone())).collect()
}

/// Every read of a page: the list, the ready list, the newest first, and the tree.
fn every_page(t: &mut Tasks) -> Vec<(Vec<u8>, ListSeen)> {
    let ready = ListArgs {
        ready_only: true,
        ..ListArgs::default()
    };
    let newest = ListQuery {
        newest_first: true,
        ..ListQuery::default()
    };
    vec![
        page(t, verbs::LIST, &ListArgs::default()),
        page(t, verbs::LIST, &ready),
        page(t, verbs::LIST, &newest),
        page(t, verbs::TREE, &TreeArgs::default()),
    ]
}

/// A caller from before names no short name, in every form `tasks.create` and `tasks.steer` had: each is made and
/// steered as before, its reads are the reads from before byte for byte, and its row holds no short name.
#[test]
fn callers_from_before_the_short_name_are_answered_as_before_and_their_tasks_have_none() {
    let mut t = Tasks::open();
    let rae = t.member("Rae");
    let first = CreateArgsFirst {
        line: "the first form".into(),
        role: Role::Task,
        brief: Brief::default(),
        parent: None,
        waits_on: Vec::new(),
        due: None,
        type_ref: None,
        assignee: None,
        open_to_take: Some(true),
        watch: false,
        origin: None,
    };
    let second = CreateArgsSecond {
        first: CreateArgsFirst {
            line: "the second form".into(),
            ..first.clone()
        },
        written_from: Vec::new(),
    };
    let keyed = CreateArgs {
        caller_key: Some(b"the one task of this".to_vec()),
        ..open("the third form with a key")
    };
    // Each form's bytes are the form's own: the first ends at `origin`, the second at `written_from`.
    let third = bytes(&open("the third form"));
    assert_eq!(bytes(&second), [bytes(&second.first), vec![0]].concat());
    let forms = [bytes(&first), bytes(&second), third, bytes(&keyed)];
    let mut plain = Vec::new();
    for form in forms {
        let output = done(t.v.owner_frame(verbs::CREATE, frame(form), project()), &verbs::CREATE).0;
        let created: Created = postcard::from_bytes(&output).expect("the answer reads");
        plain.push(created.task);
    }
    let reviewed_task = t.create_reviewed(&reviewed(open("the reviewed form"), &rae));
    for &task in &plain {
        let (output, seen, review) = got(&mut t, None, task);
        assert_eq!(output, bytes(&seen), "nothing is said after the task");
        assert_eq!(review, TaskReview::default());
        assert_eq!(stored(&mut t, task), None);
    }
    let (output, seen, review) = got(&mut t, None, reviewed_task);
    let before = (review.reviewer, review.accept_after_ms, review.wait.clone());
    assert_eq!(output, [bytes(&seen), bytes(&before)].concat(), "the review as before, and nothing after it");
    assert_eq!((review.reviewer, review.short_name), (Some(who(&rae)), None));
    for (output, page) in every_page(&mut t) {
        assert!(page.short_names.is_empty());
        let landed: TasksSeen = postcard::from_bytes(&output).expect("the landed page reads");
        assert_eq!(bytes(&landed), output, "the page ends where the landed one ends");
    }

    // A steering change from before, with no short name: the form before, byte for byte, and the task keeps its name.
    let task = t.create_reviewed(&named(open("a named task"), NAME));
    let objective = "steered as before";
    let change = [
        &[1][..],
        &bytes(&(task, None::<String>, Some(objective), None::<Vec<String>>, None::<Vec<Id>>, None::<bool>)),
    ]
    .concat();
    let steered = SteerChange {
        objective: Some(objective.into()),
        ..unchanged(task)
    };
    assert_eq!(bytes(&SteerArgs::Change(steered)), change);
    done(t.v.owner_frame(verbs::STEER, frame(change), project()), &verbs::STEER);
    let (_, seen, review) = got(&mut t, None, task);
    assert_eq!(seen.brief.expect("the brief").objective, objective);
    assert_eq!(review.short_name.as_deref(), Some(NAME));
}

/// A short name is kept trimmed, `tasks.get` gives it after the task, and every page that holds the task gives it in
/// the page's order; a steering change sets it again, one that names none keeps it, and a blank one takes it away.
#[test]
fn a_short_name_is_kept_trimmed_read_by_get_list_and_tree_and_a_steer_sets_keeps_or_takes_it_away() {
    let mut t = Tasks::open();
    let rae = t.member("Rae");
    let task = t.create_reviewed(&named(open("find the head version of a search hit"), &format!("  {NAME}\t ")));
    let plain = t.create(None, &open("a task with no short name"));
    let transport = "Iroh P2P transport";
    let reviewed_task = t.create_reviewed(&ReviewedCreateArgs {
        short_name: Some(transport.into()),
        ..reviewed(open("move the transport to iroh"), &rae)
    });
    assert_eq!(stored(&mut t, task).as_deref(), Some(NAME), "kept trimmed");

    let (_, seen, review) = got(&mut t, None, task);
    assert_eq!(seen.line, "find the head version of a search hit");
    assert_eq!(review, TaskReview { short_name: Some(NAME.into()), ..TaskReview::default() });
    let (_, _, review) = got(&mut t, Some(&rae), reviewed_task);
    assert_eq!((review.reviewer, review.short_name.as_deref()), (Some(who(&rae)), Some(transport)));
    let (output, seen, _) = got(&mut t, None, plain);
    assert_eq!(output, bytes(&seen));
    let both = BTreeMap::from([(task, NAME.to_string()), (reviewed_task, transport.to_string())]);
    for (_, page) in every_page(&mut t) {
        assert_eq!(page.tasks.len(), 3);
        assert_eq!(short_names(&page), both);
    }

    // Set again, trimmed.
    let again = "Head version of a hit";
    t.steer(&renamed(task, Some(&format!(" {again} "))));
    assert_eq!(got(&mut t, None, task).2.short_name.as_deref(), Some(again));
    assert_eq!(stored(&mut t, task).as_deref(), Some(again));
    // A change that names none keeps it, whatever else it changes.
    let line = SteerArgs::Change(SteerChange {
        line: Some("find the head version of a hit".into()),
        ..unchanged(task)
    });
    t.steer(&line);
    let (_, seen, review) = got(&mut t, None, task);
    assert_eq!((seen.line.as_str(), review.short_name.as_deref()), ("find the head version of a hit", Some(again)));
    // A change of nothing at all keeps it too.
    t.steer(&renamed(task, None));
    assert_eq!(stored(&mut t, task).as_deref(), Some(again));
    // A blank one takes it away: the task then reads as one that never had one, byte for byte.
    t.steer(&renamed(task, Some("  ")));
    let (output, seen, review) = got(&mut t, None, task);
    assert_eq!((output, review), (bytes(&seen), TaskReview::default()));
    assert_eq!(stored(&mut t, task), None);
    for (_, page) in every_page(&mut t) {
        assert_eq!(short_names(&page), BTreeMap::from([(reviewed_task, transport.to_string())]));
    }
    // And one is set on a task that had none.
    t.steer(&renamed(plain, Some(NAME)));
    assert_eq!(got(&mut t, None, plain).2.short_name.as_deref(), Some(NAME));
}

/// A short name over 40 characters, or with a control character or a line break inside, is refused in the pack's
/// words, at a create and at a steering change, and nothing is written. Characters are counted, not bytes; the
/// ceiling holds of the name once trimmed; a blank one at a create is no short name.
#[test]
fn a_short_name_over_forty_characters_or_with_a_control_character_is_refused_and_nothing_is_written() {
    let mut t = Tasks::open();
    let task = t.create_reviewed(&named(open("a named task"), NAME));
    let forty = "é".repeat(40);
    let refused = [
        ("a".repeat(41), words::INPUT_TOO_LARGE),
        (format!("{forty}é"), words::INPUT_TOO_LARGE),
        ("Search\nhit".to_string(), words::INPUT_UNREADABLE),
        ("Search\thit".to_string(), words::INPUT_UNREADABLE),
        ("\u{7}bell".to_string(), words::INPUT_UNREADABLE),
        ("Line\u{2028}sep".to_string(), words::INPUT_UNREADABLE),
        ("Para\u{2029}sep".to_string(), words::INPUT_UNREADABLE),
        ("Spoof\u{202E}txt".to_string(), words::INPUT_UNREADABLE),
        ("Iso\u{2066}late\u{2069}".to_string(), words::INPUT_UNREADABLE),
        ("Mark\u{200F}bidi".to_string(), words::INPUT_UNREADABLE),
    ];
    let before = written(&mut t);
    for (name, word) in &refused {
        assert_eq!(t.no(None, verbs::CREATE, &named(open("refused"), name)), *word, "{name:?}");
        assert_eq!(t.no(None, verbs::STEER, &renamed(task, Some(name))), *word, "{name:?}");
    }
    assert_eq!(written(&mut t), before, "nothing is written");
    assert_eq!(got(&mut t, None, task).2.short_name.as_deref(), Some(NAME));

    let wide = t.create_reviewed(&named(open("wide"), &forty));
    assert_eq!((forty.len(), stored(&mut t, wide)), (80, Some(forty.clone())));
    let padded = "b".repeat(40);
    let padded_task = t.create_reviewed(&named(open("padded"), &format!("\n  {padded}  \n")));
    assert_eq!(stored(&mut t, padded_task), Some(padded));
    let blank = t.create_reviewed(&named(open("blank"), " \t "));
    assert_eq!(stored(&mut t, blank), None);
    let (output, seen, _) = got(&mut t, None, blank);
    assert_eq!(output, bytes(&seen));
}
