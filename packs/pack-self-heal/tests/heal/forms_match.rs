//! The forms of `tasks` this pack spells again, compared with that pack's own byte for byte (the guide's mistake 15):
//! one request of `tasks.get` and of `tasks.ask`, and the real answer of `tasks.get` read as this pack reads it.

use super::harness::{FailedTry, Heal, project};
use core_pack_api::base::fingerprint::{Id, Purpose};
use pack_self_heal::tasks_forms as ours;
use pack_tasks::forms as theirs;

fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

#[test]
fn the_requests_of_tasks_get_and_tasks_ask_are_spelt_byte_for_byte_as_tasks_spells_them() {
    let task = Id::of(Purpose::new("heal.tests"), &[b"task"]);
    assert_eq!(bytes(&ours::TaskRef { task }), bytes(&theirs::TaskRef { task }));
    let who = vec![Id::of(Purpose::new("heal.tests"), &[b"person"])];
    let our_ask = ours::AskArgs { task: None, spec: ours::AskSpec { what: "seen?".into(), options: vec![ours::AskOption { id: "seen".into(), then: "nothing".into() }], rec: None, who: who.clone(), need: 1, decide: None, until: None, default: ours::DefaultBranch::Hold, consult: false, about: None } };
    let their_ask = theirs::AskArgs { task: None, spec: theirs::AskSpec { what: "seen?".into(), options: vec![theirs::AskOption { id: "seen".into(), then: "nothing".into() }], rec: None, who, need: 1, decide: None, until: None, default: theirs::DefaultBranch::Hold, consult: false, about: None } };
    assert_eq!(bytes(&our_ask), bytes(&their_ask));
    let asked = theirs::Asked { ask: task, state: theirs::TaskState::Asked };
    assert_eq!(postcard::from_bytes::<ours::Asked>(&bytes(&asked)).expect("reads").ask, task);
}

#[test]
fn the_answer_of_tasks_get_for_a_failed_try_reads_as_this_pack_reads_it() {
    let mut heal = Heal::open();
    let bea = heal.person("Bea", None, project());
    let FailedTry { task, .. } = heal.failed_try(&bea, "sow the broad beans");
    let output = proofs_host::done(heal.vault.owner_answer(pack_tasks::verbs::GET, &theirs::TaskRef { task }, project()), &pack_tasks::verbs::GET).0;
    let theirs: theirs::TaskSeen = postcard::from_bytes(&output).expect("tasks reads its own answer");
    let ours: ours::TaskSeenHead = postcard::from_bytes(&output).expect("this pack reads the head of the answer");
    let result = ours.result.expect("a failed try's task has its result");
    assert_eq!((ours.task, result.outcome), (task, ours::Outcome::Failed));
    assert_eq!(theirs.result.map(|result| (result.attempt, result.text)), Some((result.attempt, result.text)));
}
