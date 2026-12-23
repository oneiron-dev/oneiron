//! The link's rules against the real pack `tasks`: a task made by `tasks.create`, bound and unbound by this pack.

use crate::{TEST, home, installed_with_tasks, rows_of_the_pack};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use pack_linear::forms::{BindArgs, EventKind, IssueRef, LinkState, MappingEdit, MappingOp, MappingSeen, ProvenanceArgs, ProvenancePage, TaskRef};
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

/// The forms this pack spells for `tasks` are the published ones, byte for byte: a revise this pack sends (the line
/// only, at the edit number told) reads in the real pack's form and writes back the same bytes; the real port's
/// request, with its place and its edit number at the end, reads in this pack's `TrackerChanged` and writes back the
/// same bytes; and the real `tasks.get`'s answer reads in this pack's `TaskSeen`.
#[test]
fn the_forms_of_tasks_this_pack_spells_are_the_real_packs_byte_for_byte() {
    let task = Id::of(TEST, &[b"a task"]);
    let ours = pack_linear::tasks_forms::ReviseArgs::line(task, "a line".into(), 3);
    let bytes = postcard::to_allocvec(&ours).expect("bytes");
    let theirs: pack_tasks::forms::ReviseArgs = postcard::from_bytes(&bytes).expect("the real form");
    assert_eq!((theirs.task, theirs.line.as_deref(), theirs.objective.as_deref(), theirs.priority, theirs.expected), (task, Some("a line"), None, None, Some(3)));
    assert_eq!(postcard::to_allocvec(&theirs).expect("bytes"), bytes, "the revise's bytes are the real form's");
    let told = pack_tasks::forms::TrackerChanged { task, how: pack_tasks::forms::TrackerHow::Changed, seen: None, place: Some(home()), edits: 7 };
    let bytes = postcard::to_allocvec(&told).expect("bytes");
    let ours: pack_linear::tasks_forms::TrackerChanged = postcard::from_bytes(&bytes).expect("this pack's form");
    assert_eq!((ours.task, ours.place, ours.edits), (task, Some(home()), 7));
    assert_eq!(postcard::to_allocvec(&ours).expect("bytes"), bytes, "the port's request's bytes are the real form's");
    let revised = pack_tasks::forms::Revised { task, revision: 2, edits: 5 };
    let ours: pack_linear::tasks_forms::Revised = postcard::from_bytes(&postcard::to_allocvec(&revised).expect("bytes")).expect("this pack's form");
    assert_eq!((ours.task, ours.revision, ours.edits), (task, 2, 5), "the revise's answer reads in this pack's form, its edit number too");
    let mut vault = installed_with_tasks();
    let made = a_task(&mut vault, "read me back", home());
    let seen: pack_linear::tasks_forms::TaskSeen = vault.owner(pack_tasks::verbs::GET, &TaskRef { task: made }, home());
    assert_eq!((seen.task, seen.line.as_str()), (made, "read me back"));
}

/// A change is told with the task in it, and the task's place and edit number stand after it: the real port's
/// request, to a task's last field and the last way an ask settles, reads in this pack's form.
#[test]
fn a_change_told_with_its_task_reads_to_its_place_and_its_edit_number() {
    use pack_tasks::forms::{AskSeen, AskSpecFirst, DefaultBranch, Settled, TaskSeen};
    use pack_tasks::forms::{TrackerChanged, TrackerHow};
    let mut vault = installed_with_tasks();
    let task = a_task(&mut vault, "told whole", home());
    let mut seen: TaskSeen = vault.owner(pack_tasks::verbs::GET, &TaskRef { task }, home());
    seen.done_at = Some(Moment(9));
    let spec = AskSpecFirst {
        what: "which one?".into(),
        options: Vec::new(),
        rec: None,
        who: Vec::new(),
        need: 1,
        decide: None,
        until: None,
        default: DefaultBranch::Hold,
        consult: false,
    };
    seen.ask = Some(AskSeen {
        asker: task,
        spec,
        words: Vec::new(),
        settlement: Some(Settled::InWords),
    });
    let told = TrackerChanged {
        task,
        how: TrackerHow::Changed,
        seen: Some(seen),
        place: Some(home()),
        edits: 7,
    };
    let bytes = postcard::to_allocvec(&told).expect("bytes");
    let ours: pack_linear::tasks_forms::TrackerChanged =
        postcard::from_bytes(&bytes).expect("this pack's form");
    assert_eq!((ours.task, ours.place, ours.edits), (task, Some(home()), 7));
    let again = postcard::to_allocvec(&ours).expect("bytes");
    assert_eq!(again, bytes, "it writes back the real form's bytes");
}

fn a_bound_task(vault: &mut Vault, line: &str, issue_id: &str, place: Place) -> Id {
    let task = a_task(vault, line, place);
    let _: LinkState = vault.owner(verbs::BIND, &BindArgs { task, issue: Some(issue(issue_id)) }, place);
    task
}

fn the_team_is_set(vault: &mut Vault) {
    proofs_host::done(vault.set(None, keys::TEAM, Value::Text("team-1".into())), &core_pack_api::base::register::Name::new("setting.set"));
}

/// One real event of the task: the Owner, the task's owner, unlinks it (a mapping edit). Its provenance holds it.
fn an_event(vault: &mut Vault, task: Id, place: Place) -> ProvenancePage {
    let edit = MappingEdit { task, expected_mapping_revision: 1, op: MappingOp::Unlink };
    let _: LinkState = vault.owner(verbs::MAPPING_EDIT, &edit, place);
    let page: ProvenancePage = vault.owner(verbs::PROVENANCE, &ProvenanceArgs { task, before: None, count: None }, place);
    assert_eq!(page.events.iter().map(|e| e.kind).collect::<Vec<_>>(), vec![EventKind::MappingEdit], "the Owner reads the task's event");
    page
}

/// Sentence 5: a Member who cannot read the task reads neither its link nor its provenance, though both stand (the
/// Owner reads an event of it); the same Member reads the link and the events of a task he is shown. Out of his
/// place he holds no power: the core's refusal, for each verb with its own form.
#[test]
fn a_member_who_cannot_read_the_task_reads_neither_its_link_nor_its_provenance() {
    let mut vault = installed_with_tasks();
    the_team_is_set(&mut vault);
    let elsewhere = Place::whole_world(Id::of(TEST, &[b"another world"]));
    let hidden = a_bound_task(&mut vault, "not his", "issue-hidden", elsewhere);
    an_event(&mut vault, hidden, elsewhere);
    let shown = a_bound_task(&mut vault, "his", "issue-shown", home());
    let member = vault.let_in("member", Some(home()));
    let seen: MappingSeen = proofs_host::decode(&proofs_host::done(vault.call_as(&member.key, verbs::MAPPING, &TaskRef { task: shown }, home()), &verbs::MAPPING).0);
    assert_eq!(seen.link.and_then(|l| l.issue).map(|i| i.issue_id), Some("issue-shown".to_owned()), "the control: his task's link is read");
    an_event(&mut vault, shown, home());
    let his = ProvenanceArgs { task: shown, before: None, count: None };
    let page: ProvenancePage = proofs_host::decode(&proofs_host::done(vault.call_as(&member.key, verbs::PROVENANCE, &his, home()), &verbs::PROVENANCE).0);
    assert_eq!(page.events.len(), 1, "the control: his task's event is read");
    let hidden_args = ProvenanceArgs { task: hidden, before: None, count: None };
    assert_eq!(refused(vault.call_as(&member.key, verbs::MAPPING, &TaskRef { task: hidden }, home())).word, words::NO_SUCH_TASK);
    assert_eq!(refused(vault.call_as(&member.key, verbs::PROVENANCE, &hidden_args, home())).word, words::NO_SUCH_TASK);
    assert_eq!(refused(vault.call_as(&member.key, verbs::MAPPING, &TaskRef { task: hidden }, elsewhere)).word, core_grant::words::MISSING_POWER);
    assert_eq!(refused(vault.call_as(&member.key, verbs::PROVENANCE, &hidden_args, elsewhere)).word, core_grant::words::MISSING_POWER);
}

/// Sentence 6's positive side, by the scan: before the erase the link and the issue row are stored.
#[test]
fn before_the_erase_the_link_and_its_issue_row_are_stored() {
    let mut vault = installed_with_tasks();
    the_team_is_set(&mut vault);
    let task = a_bound_task(&mut vault, "erase me", "issue-erased", home());
    an_event(&mut vault, task, home());
    let mut stored = rows_of_the_pack(&mut vault);
    stored.sort();
    assert_eq!(stored, vec!["linear.event", "linear.issue", "linear.link"]);
}

/// The reading's HIGH 10: an issue released by one task and bound to ANOTHER would join the first task's lineage
/// (its erase would take the live row). Until the core frees a key (ISSUE-KEY-RELEASE) that rebind is refused with
/// a word of its own; the task that released the issue binds it again.
#[test]
fn an_issue_released_by_one_task_is_not_bound_to_another_until_the_key_is_freed() {
    let mut vault = installed_with_tasks();
    proofs_host::done(vault.set(None, keys::TEAM, Value::Text("team-1".into())), &core_pack_api::base::register::Name::new("setting.set"));
    let first = a_bound_task(&mut vault, "first holder", "issue-9", home());
    let _: LinkState = vault.owner(verbs::UNBIND, &TaskRef { task: first }, home());
    let second = a_task(&mut vault, "second holder", home());
    assert_eq!(refused(vault.owner_answer(verbs::BIND, &BindArgs { task: second, issue: Some(issue("issue-9")) }, home())).word, words::ISSUE_RELEASED);
    let again: LinkState = vault.owner(verbs::BIND, &BindArgs { task: first, issue: Some(issue("issue-9")) }, home());
    assert!(again.bound, "the task that released the issue binds it again");
}
