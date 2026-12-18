//! A Grant permits calls at the project. Only its current seats qualify someone for work.

use core_gate::core_body::part_a::project::{self, Revised};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Axis, Place};
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use pack_tasks::facts::Fact;
use pack_tasks::forms::{
    AssignArgs, CreateArgs, Created, DispatchArgs, FactRow, FinishArgs, Moved, NoteArgs, TaskRef,
    TaskSeen,
};
use pack_tasks::state::TaskState;
use pack_tasks::{body, declaration, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, refused};
use serde::Serialize;

// As in Vault::start_project, the owner's device signs while the vault is closed. The Gate
// exposes Revised but not Project's proof type, so mirror its signed variant on the wire.
#[derive(Serialize)]
enum Proof {
    Signed {
        key: PublicKey,
        signature: Signature,
    },
}

fn revise_seats(v: &mut Vault, place: Place, member: Option<LetIn>, lead: Option<LetIn>) {
    let Axis::One(id) = place.project else {
        panic!("expected a project")
    };
    let draft = v.owner(project::DRAFT_REVISION, &id, place);
    let Revised::Unsigned(mut revision) = Revised::Unsigned(draft) else {
        unreachable!()
    };
    revision.seats.members = member.into_iter().map(|m| m.person).collect();
    revision.seats.lead = lead.map(|l| l.person);

    let owner = v.owner_person();
    let keys = v.host().gate().speaking_keys();
    let bytes = postcard::to_allocvec(&(&revision, owner)).unwrap();
    v.close();
    let store = Keystore::open(&v.machine.keys()).unwrap();
    let (key, _) = keys
        .into_iter()
        .find(|(key, who)| *who == owner && store.holds(&KeyHandle(key.id())))
        .expect("the first machine holds the owner's signing key");
    let signature = store
        .sign(
            &KeyHandle(key.id()),
            Purpose::new("project.revision_signature"),
            &bytes,
        )
        .unwrap();
    drop(store);
    v.reopen();
    let signed =
        postcard::to_allocvec(&(revision, owner, Proof::Signed { key, signature })).unwrap();
    let change = Revised::Signed(postcard::from_bytes(&signed).unwrap());
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&change).unwrap(),
        ..ActInput::default()
    };
    let answer = v.owner_frame(project::REVISE, frame, place);
    v.done_or_confirmed(answer, &project::REVISE);
}

fn open_task(v: &mut Vault, place: Place, line: &str) -> TaskRef {
    let mut args = CreateArgs::line(line);
    args.open_to_take = Some(true);
    let made: Created = v.owner(verbs::CREATE, &args, place);
    TaskRef { task: made.task }
}

fn finish(task: TaskRef) -> FinishArgs {
    FinishArgs {
        task: task.task,
        result: "checked".into(),
        attempt: None,
        behind: None,
        judged: None,
    }
}

#[test]
fn live_project_roster() {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    let world = Id::of(Purpose::new("tasks.tests"), &[b"live roster"]);
    let place = v.start_project("Roster", world);
    let b = v.let_in("B", Some(place));
    let o = v.let_in("O", Some(place));
    revise_seats(&mut v, place, Some(b), None);

    // Even from the wider world, the second gift must stop the entire dispatch.
    let first = open_task(&mut v, place, "Check the cover");
    let second = open_task(&mut v, place, "Check the index");
    let give = AssignArgs {
        task: first.task,
        to: b.person.into(),
    };
    let outside = AssignArgs {
        task: second.task,
        to: o.person.into(),
    };
    let dispatch = DispatchArgs {
        gives: vec![give, outside],
    };
    let refusal = refused(v.owner_answer(verbs::DISPATCH, &dispatch, Place::whole_world(world)));
    assert_eq!(refusal.word, words::NOT_ON_ROSTER);
    let facts: Vec<_> = v
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::FACT)
        .map(|(_, row)| row.read_in_form::<FactRow>().unwrap().fact)
        .collect();
    assert_eq!(facts.len(), 2);
    assert!(facts.iter().all(|fact| matches!(fact, Fact::Owner { .. })));
    v.reopen();

    let denied = refused(v.owner_answer(verbs::ASSIGN, &outside, place));
    assert_eq!(denied.word, words::NOT_ON_ROSTER);
    let denied = refused(v.call_as(&o.key, verbs::TAKE, &second, place));
    assert_eq!(denied.word, words::NOT_ON_ROSTER);
    let taken: Moved = v.done_by(Some(b.key), verbs::TAKE, &second, place);
    assert_eq!(taken.state, TaskState::Taken);
    let done: Moved = v.done_by(Some(b.key), verbs::FINISH, &finish(second), place);
    assert_eq!(done.state, TaskState::Done);

    let _: Moved = v.owner(verbs::ASSIGN, &give, place);
    let _: Moved = v.done_by(Some(b.key), verbs::ACCEPT, &first, place);
    let mut create = CreateArgs::line("Check the title");
    create.assignee = Some(o.person.into());
    assert_eq!(
        refused(v.owner_answer(verbs::CREATE, &create, place)).word,
        words::NOT_ON_ROSTER
    );
    create.assignee = Some(b.person.into());
    let waiting: Created = v.owner(verbs::CREATE, &create, place);

    // Change seats, not Grants. B may no longer finish, accept or be named by redo.
    revise_seats(&mut v, place, None, Some(o));
    let denied = refused(v.call_as(&b.key, verbs::FINISH, &finish(first), place));
    assert_eq!(denied.word, words::NOT_ON_ROSTER);
    let held: TaskSeen = v.owner(verbs::GET, &first, place);
    assert_eq!(held.holder, Some(b.person.into()));
    assert_eq!(held.state, TaskState::Taken);
    let pending = TaskRef { task: waiting.task };
    let denied = refused(v.call_as(&b.key, verbs::ACCEPT, &pending, place));
    assert_eq!(denied.word, words::NOT_ON_ROSTER);
    let redo = NoteArgs {
        task: second.task,
        text: String::new(),
        attempt: None,
    };
    let denied = refused(v.owner_answer(verbs::REDO, &redo, place));
    assert_eq!(denied.word, words::NOT_ON_ROSTER);

    // The board member and the new lead qualify without a members entry.
    let board = AssignArgs {
        task: pending.task,
        to: v.owner_person().into(),
    };
    let _: Moved = v.owner(verbs::REASSIGN, &board, place);
    let lead = AssignArgs {
        task: first.task,
        to: o.person.into(),
    };
    let _: Moved = v.owner(verbs::REASSIGN, &lead, place);
    let _: Moved = v.done_by(Some(o.key), verbs::ACCEPT, &first, place);
    let recovered: Moved = v.done_by(Some(o.key), verbs::FINISH, &finish(first), place);
    assert_eq!(recovered.state, TaskState::Done);
}
