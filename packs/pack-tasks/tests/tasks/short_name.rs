//! A task's short name: kept trimmed from `tasks.create`, set again, kept or taken away by `tasks.steer`, and given by
//! `tasks.get`, `tasks.list` and `tasks.tree`. A caller that names none, in any form from before, is answered as before.

use crate::laboratory::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_tasks::forms::*;
use pack_tasks::{verbs, words};
use proofs_host::models::encode as bytes;
use proofs_host::{LetIn, done};
use serde::Serialize;
use std::collections::BTreeMap;

const NAME: &str = "Search hit head version";

fn named(create: CreateArgs, short_name: &str) -> ReviewedCreateArgs {
    ReviewedCreateArgs {
        short_name: Some(short_name.into()),
        ..create.into()
    }
}

fn renamed(task: Id, short_name: Option<&str>) -> SteerArgs {
    SteerArgs::Change(SteerChange {
        short_name: short_name.map(String::from),
        ..unchanged(task)
    })
}

fn stored(t: &mut Tasks, task: Id) -> Option<String> {
    let key = RowKey::by_id(TABLE_ENTITY, task);
    let rows = t.v.rows_and_reopen();
    let (_, row) = rows.iter().find(|(at, _)| *at == key).expect("the task's row");
    let body: EntityBody = row.read().expect("an entity");
    body.fields.get("short_name").cloned()
}

fn got(t: &mut Tasks, who: Option<&LetIn>, task: Id) -> (Vec<u8>, TaskSeen, TaskReview) {
    let input = proofs_host::openings::plain(&of(task));
    let answer = t.v.call(who.map(|p| p.key), verbs::GET, input, project());
    let output = done(answer, &verbs::GET).0;
    let (seen, review) = postcard::from_bytes(&output).expect("the answer reads");
    (output, seen, review)
}

fn page(t: &mut Tasks, verb: Name, args: &impl Serialize) -> (Vec<u8>, ListSeen) {
    let output = done(t.v.owner_answer(verb.clone(), args, project()), &verb).0;
    let page = postcard::from_bytes(&output).expect("the page reads");
    (output, page)
}

/// The short names a page gives, which stand in the page's order.
#[track_caller]
fn short_names(page: &ListSeen) -> BTreeMap<Id, String> {
    let mut tasks = page.tasks.iter().map(|(_, seen)| seen.task);
    let mut names = BTreeMap::new();
    for named in &page.short_names {
        assert!(tasks.any(|id| id == named.task), "missing or misplaced task {:?}", named.task);
        assert!(names.insert(named.task, named.short_name.clone()).is_none());
    }
    names
}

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

#[test]
fn callers_from_before_the_short_name_are_answered_as_before_and_their_tasks_have_none() {
    let (mut t, [rae]) = Tasks::open().with_members(["Rae"]);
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
    let reviewed_task = t.create(None, &reviewed(open("the reviewed form"), &rae));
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

    let task = t.create(None, &named(open("a named task"), NAME));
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

#[test]
fn a_short_name_is_kept_trimmed_read_by_get_list_and_tree_and_a_steer_sets_keeps_or_takes_it_away() {
    let (mut t, [rae]) = Tasks::open().with_members(["Rae"]);
    let line = open("find the head version of a search hit");
    let task = t.create(None, &named(line, &format!("  {NAME}\t ")));
    let plain = t.create(None, &open("a task with no short name"));
    let transport = "Iroh P2P transport";
    let mut args = reviewed(open("move the transport to iroh"), &rae);
    args.short_name = Some(transport.into());
    let reviewed_task = t.create(None, &args);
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

    let again = "Head version of a hit";
    t.steer(&renamed(task, Some(&format!(" {again} "))));
    assert_eq!(got(&mut t, None, task).2.short_name.as_deref(), Some(again));
    assert_eq!(stored(&mut t, task).as_deref(), Some(again));
    let line = SteerArgs::Change(SteerChange {
        line: Some("find the head version of a hit".into()),
        ..unchanged(task)
    });
    t.steer(&line);
    let (_, seen, review) = got(&mut t, None, task);
    assert_eq!((seen.line.as_str(), review.short_name.as_deref()), ("find the head version of a hit", Some(again)));
    t.steer(&renamed(task, None));
    assert_eq!(stored(&mut t, task).as_deref(), Some(again));
    t.steer(&renamed(task, Some("  ")));
    let (output, seen, review) = got(&mut t, None, task);
    assert_eq!((output, review), (bytes(&seen), TaskReview::default()));
    assert_eq!(stored(&mut t, task), None);
    for (_, page) in every_page(&mut t) {
        assert_eq!(short_names(&page), BTreeMap::from([(reviewed_task, transport.to_string())]));
    }
    t.steer(&renamed(plain, Some(NAME)));
    assert_eq!(got(&mut t, None, plain).2.short_name.as_deref(), Some(NAME));
}

/// The 40-character limit applies after trimming and counts Unicode characters.
#[test]
fn a_short_name_over_forty_characters_or_with_a_control_character_is_refused_and_nothing_is_written() {
    let mut t = Tasks::open();
    let task = t.create(None, &named(open("a named task"), NAME));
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
    let before = t.stored();
    for (name, word) in refused {
        let create = named(open("refused"), &name);
        t.refuses(None, verbs::CREATE, &create, word.clone());
        t.refuses(None, verbs::STEER, &renamed(task, Some(&name)), word);
    }
    assert_eq!(t.stored(), before, "nothing is written");
    assert_eq!(got(&mut t, None, task).2.short_name.as_deref(), Some(NAME));

    let wide = t.create(None, &named(open("wide"), &forty));
    assert_eq!((forty.len(), stored(&mut t, wide)), (80, Some(forty.clone())));
    let padded = "b".repeat(40);
    let padded_task = t.create(None, &named(open("padded"), &format!("\n  {padded}  \n")));
    assert_eq!(stored(&mut t, padded_task), Some(padded));
    let blank = t.create(None, &named(open("blank"), " \t "));
    assert_eq!(stored(&mut t, blank), None);
    let (output, seen, _) = got(&mut t, None, blank);
    assert_eq!(output, bytes(&seen));
}
