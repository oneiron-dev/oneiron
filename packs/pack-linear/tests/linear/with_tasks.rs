//! The link's rules against the real pack `tasks`: a task made by `tasks.create`, bound and unbound by this pack.

use crate::{TEST, home, installed_with_tasks, rows_of_the_pack};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_linear::forms::{BindArgs, IssueRef, LinkState, MappingSeen, TaskRef};
use pack_linear::{keys, verbs, words};
use pack_tasks::forms::{CreateArgs, Created};
use proofs_host::{Vault, refused};

fn a_task(vault: &mut Vault, line: &str, place: Place) -> Id {
    let created: Created = vault.owner(pack_tasks::verbs::CREATE, &CreateArgs::line(line), place);
    created.task
}

fn issue(id: &str) -> IssueRef {
    IssueRef { issue_id: id.into(), team_id: "team-1".into(), identifier: "ENG-1".into() }
}

/// Ruling 5 (the guide, mistake 17): an unbind keeps the link's row with a state that says unbound, never a plain
/// delete of a row that travels; and the link's generation only goes up, so a rebind is a new generation (an old
/// expected revision never reads as current again, a create of it is a new operation).
#[test]
fn an_unbind_keeps_the_link_unbound_and_a_rebind_is_a_new_generation() {
    let mut vault = installed_with_tasks();
    let task = a_task(&mut vault, "mirror me", home());
    let bound: LinkState = vault.owner(verbs::BIND, &BindArgs { task, issue: None }, home());
    assert_eq!((bound.bound, bound.mapping_revision), (true, 1));
    let unbound: LinkState = vault.owner(verbs::UNBIND, &TaskRef { task }, home());
    assert!(!unbound.bound);
    let seen: MappingSeen = vault.owner(verbs::MAPPING, &TaskRef { task }, home());
    assert_eq!((seen.opted_out, seen.mapping_revision), (true, 2));
    let again: LinkState = vault.owner(verbs::BIND, &BindArgs { task, issue: None }, home());
    assert_eq!((again.bound, again.mapping_revision), (true, 3));
    assert_eq!(refused(vault.owner_answer(verbs::UNBIND, &TaskRef { task: Id::of(TEST, &[b"no task"]) }, home())).word, words::NOT_BOUND);
    let _: LinkState = vault.owner(verbs::UNBIND, &TaskRef { task }, home());
    assert!(rows_of_the_pack(&mut vault).contains(&"linear.link".to_owned()), "the row stays, unbound");
}

/// Ruling 2: the one-issue rule is kept by a KEY, never by a scan of the links the caller sees. An admin of one
/// world cannot bind an issue a task of another world (which he is not shown) links; the refusal names no task.
#[test]
fn an_issue_a_hidden_task_links_cannot_be_bound_again() {
    let mut vault = installed_with_tasks();
    proofs_host::done(vault.set(None, keys::TEAM, Value::Text("team-1".into())), &core_pack_api::base::register::Name::new("setting.set"));
    let elsewhere = Place::whole_world(Id::of(TEST, &[b"another world"]));
    let hidden = a_task(&mut vault, "linked elsewhere", elsewhere);
    let _: LinkState = vault.owner(verbs::BIND, &BindArgs { task: hidden, issue: Some(issue("issue-1")) }, elsewhere);
    let mine = a_task(&mut vault, "mine", home());
    let admin = vault.let_in("admin-of-home", Some(home()));
    vault.give(Holder::person(admin.person), Some(core_pack_api::decls::grant::roles::ADMIN), &[], core_grant::Reach::At(home()));
    let word = refused(vault.call_as(&admin.key, verbs::BIND, &BindArgs { task: mine, issue: Some(issue("issue-1")) }, home())).word;
    assert_ne!(word, words::NO_SUCH_TASK, "the admin is shown his own task");
    assert!(matches!(word.as_str(), "memory.not_shown" | "gate.outside_the_place" | "linear.issue_taken"), "refused: {word}");
    // The Owner, who sees both, is told the issue is taken.
    assert_eq!(refused(vault.owner_answer(verbs::BIND, &BindArgs { task: mine, issue: Some(issue("issue-1")) }, home())).word, words::ISSUE_TAKEN);
}

/// The forms this pack spells for `tasks` are the published ones, byte for byte: a revise this pack sends reads
/// in the real pack's form, and the real `tasks.get`'s answer reads in this pack's `TaskSeen`.
#[test]
fn the_forms_of_tasks_this_pack_spells_are_the_real_packs_byte_for_byte() {
    let task = Id::of(TEST, &[b"a task"]);
    let ours = pack_linear::tasks_forms::ReviseArgs::of(task, Some("a line".into()), Some(String::new()));
    let theirs: pack_tasks::forms::ReviseArgs = postcard::from_bytes(&postcard::to_allocvec(&ours).expect("bytes")).expect("the real form");
    assert_eq!((theirs.task, theirs.line.as_deref(), theirs.objective.as_deref(), theirs.priority), (task, Some("a line"), Some(""), None));
    let mut vault = installed_with_tasks();
    let made = a_task(&mut vault, "read me back", home());
    let seen: pack_linear::tasks_forms::TaskSeen = vault.owner(pack_tasks::verbs::GET, &TaskRef { task: made }, home());
    assert_eq!((seen.task, seen.line.as_str()), (made, "read me back"));
}
