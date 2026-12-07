//! The pack in a real, rooted vault on disk through the base host's Gate (the set-up of `proofs-host`): ONE test
//! binary. Every row is written through a verb; no test gives a Grant or lifts a hold by hand.

mod gate;
mod skills;
mod skills_fixture;
mod skills_real;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_outcome_attribution::forms::{OutcomeSeen, OutcomesAsked, OutcomesSeen, ReliabilityAnswer, ReliabilityAsked};
use pack_outcome_attribution::{body, declaration, verbs};
use core_gate::types::CallAnswer;
use core_secret::KeyHandle;
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("attribution.tests"), &[b"home"]))
}

/// One facet of home: a place inside home, narrower than it.
pub fn facet() -> Place {
    Place { facet: Axis::One(Id::of(Purpose::new("attribution.tests"), &[b"a facet"])), ..home() }
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("attribution.tests"), &[b"elsewhere"]))
}

pub fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// A vault with the landed pack `tasks` and this one, each installed with the core's verb and a tick.
pub fn open() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(declaration(), body()));
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    vault
}

/// A try of `who` (`None`: the Owner) that ends as `failed` or done, through the real pack's verbs.
pub fn a_try(vault: &mut Vault, who: Option<KeyHandle>, line: &str, failed: bool) -> Id {
    a_try_riding(vault, who, line, failed, |_, _| {})
}

/// A try as [`a_try`], with `ride` called once the try is open (to show the run a version) and before it ends.
pub fn a_try_riding(vault: &mut Vault, who: Option<KeyHandle>, line: &str, failed: bool, ride: impl FnOnce(&mut Vault, Id)) -> Id {
    a_try_riding_at(vault, who, line, failed, home(), ride)
}

/// A try as [`a_try_riding`], at `place`.
pub fn a_try_riding_at(vault: &mut Vault, who: Option<KeyHandle>, line: &str, failed: bool, place: Place, ride: impl FnOnce(&mut Vault, Id)) -> Id {
    // The doer makes the task too: `tasks.fail` is its owner's move, and the result names who ended the try.
    let args = pack_tasks::forms::CreateArgs { open_to_take: Some(true), ..pack_tasks::forms::CreateArgs::line(line) };
    let created: pack_tasks::forms::Created = decoded(vault.call(who, pack_tasks::verbs::CREATE, frame(&args), place), &pack_tasks::verbs::CREATE);
    let task = created.task;
    let taken = vault.call(who, pack_tasks::verbs::TAKE, frame(&pack_tasks::forms::TaskRef { task }), place);
    vault.done_or_confirmed(taken, &pack_tasks::verbs::TAKE);
    ride(vault, task);
    let ended = if failed {
        vault.call(who, pack_tasks::verbs::FAIL, frame(&pack_tasks::forms::NoteArgs { task, text: format!("{line}: did not hold"), attempt: None }), place)
    } else {
        let args = pack_tasks::forms::FinishArgs { task, attempt: None, result: format!("{line}: done"), behind: None, judged: None };
        vault.call(who, pack_tasks::verbs::FINISH, frame(&args), place)
    };
    let verb = if failed { pack_tasks::verbs::FAIL } else { pack_tasks::verbs::FINISH };
    vault.done_or_confirmed(ended, &verb);
    task
}

/// Every outcome the Owner reads at home.
pub fn outcomes(vault: &mut Vault) -> Vec<OutcomeSeen> {
    let seen: OutcomesSeen = vault.owner(verbs::OUTCOMES, &OutcomesAsked { type_id: None, rows: Vec::new(), count: 0 }, home());
    seen.outcomes
}

/// The estimate of an executor at every type, as the Owner reads it at home.
pub fn reliability(vault: &mut Vault, executor: Id) -> ReliabilityAnswer {
    vault.owner(verbs::RELIABILITY, &ReliabilityAsked { executor, work_type: None }, home())
}

pub fn frame<T: Serialize>(args: &T) -> core_pack_api::ActInput {
    core_pack_api::ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..core_pack_api::ActInput::default() }
}

/// How many stored rows one table holds, read after a close; the vault is opened again.
pub fn rows_in(vault: &mut Vault, table: &Name) -> usize {
    let count = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).count();
    vault.reopen();
    count
}

pub fn decoded<T: serde::de::DeserializeOwned>(answer: CallAnswer, verb: &Name) -> T {
    decode(&done(answer, verb).0)
}

pub fn key_of_task(task: Id) -> RowKey {
    RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, task)
}
