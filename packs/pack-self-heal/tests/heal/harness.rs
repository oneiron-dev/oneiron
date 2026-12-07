//! The vault the tests share: rooted, opened through the base host, with `tasks` and `heal` installed by the core's
//! verb and one tick. Every row is written through a verb. A role (guest, steward, delegate) is given with the
//! set-up's own `give`, the one `let_in` itself uses for a member's role: no power by name, no hold lifted by hand.

use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{EntityBody, RecordBody, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use std::collections::BTreeMap;
use core_secret::KeyHandle;
use pack_self_heal::diagnostic::{ActorClass, Criticality, Invariant, ReplayCoordinate, SourceKind};
use pack_self_heal::forms::ObserveArgs;
use pack_tasks::forms::{CreateArgs, Created, Moved, NoteArgs, TaskRef};
use proofs_host::{Build, Vault, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The project the rows of a test live in.
pub fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("heal.tests"), &[b"project"]))
}

/// Another place of the vault.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("heal.tests"), &[b"elsewhere"]))
}

pub struct Heal {
    pub vault: Vault,
}

/// A try that ended failed: its task, the try, and the result that ended it.
#[derive(Clone, Copy)]
pub struct FailedTry {
    pub task: Id,
    pub attempt: Id,
    pub result: Id,
}

#[derive(Clone, Copy)]
pub struct Person {
    pub id: Id,
    pub key: KeyHandle,
}

impl Heal {
    /// Installed and ready with no step by hand: open, install `tasks` and `heal`, one tick each.
    pub fn open() -> Heal {
        let build = Build::default().with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(pack_self_heal::declaration(), pack_self_heal::body());
        let mut vault = Vault::open(build);
        vault.install(&pack_tasks::declaration());
        vault.install(&pack_self_heal::declaration());
        // The Owner's own row: reversible work goes with no ask (the vault's shipped table asks for a guest's and
        // an agent's acts). It is his word, written with the core's verb; no hold is lifted by hand.
        vault.never_ask_for_reversible_work();
        Heal { vault }
    }

    /// A person let in with the role `role` at `at` (`None`: a member's role there).
    pub fn person(&mut self, label: &str, role: Option<Name>, at: Place) -> Person {
        let let_in = match role {
            None => self.vault.let_in(label, Some(at)),
            Some(role) => {
                let let_in = self.vault.let_in(label, None);
                self.vault.give(Holder::person(let_in.person), Some(role), &[], Reach::At(at));
                let_in
            }
        };
        Person { id: let_in.person.into(), key: let_in.key }
    }

    /// An AGENT of the vault with an agent's Grant (the role `delegate`) at `at`.
    pub fn agent(&mut self, label: &str, at: Place) -> Person {
        let let_in = self.vault.let_in_agent(label, None);
        self.vault.give(Holder::person(let_in.person), Some(core_pack_api::decls::grant::roles::DELEGATE), &[], Reach::At(at));
        Person { id: let_in.person.into(), key: let_in.key }
    }

    pub fn answer<T: Serialize>(&mut self, who: Option<&Person>, verb: Name, args: &T, place: Place) -> CallAnswer {
        match who {
            Some(person) => self.vault.call_as(&person.key, verb, args, place),
            None => self.vault.owner_answer(verb, args, place),
        }
    }

    /// An agent's act, asked of the Owner (Check-in's table asks for an agent's act) and answered yes through the
    /// core's own ask: the word its receipt ends in, or its refusal's.
    pub fn agent_act<T: Serialize>(&mut self, agent: &Person, verb: Name, args: &T) -> Option<Name> {
        match self.answer(Some(agent), verb, args, project()) {
            CallAnswer::Done { receipt, .. } => receipt.word,
            CallAnswer::Refused { refusal, .. } => Some(refusal.word),
            CallAnswer::Held { held, receipt } => {
                self.ask_reaches_the_owner();
                self.vault.answer_the_ask_of(held);
                let (ends, refused) = self.vault.confirm_every_open_ask();
                refused.last().map(|refusal| refusal.word.clone()).or_else(|| ends.into_iter().filter(|end| end.call == receipt.call).next_back().and_then(|end| end.word))
            }
        }
    }

    /// An agent's act run as `agent_act` runs it: the receipt it ended with (`None`: refused, or no end at hand).
    pub fn agent_act_ended<T: Serialize>(&mut self, agent: &Person, verb: Name, args: &T) -> Option<core_gate::types::Receipt> {
        match self.answer(Some(agent), verb, args, project()) {
            CallAnswer::Done { receipt, .. } => Some(receipt),
            CallAnswer::Refused { .. } => None,
            CallAnswer::Held { held, receipt } => {
                self.ask_reaches_the_owner();
                self.vault.answer_the_ask_of(held);
                let (ends, _) = self.vault.confirm_every_open_ask();
                ends.into_iter().filter(|end| end.call == receipt.call).next_back()
            }
        }
    }

    /// Check-in's ladder may ask someone else first and reach the Owner after a rung's wait: a minute at a time,
    /// at most an hour, until an ask is open to him.
    fn ask_reaches_the_owner(&mut self) {
        for _ in 0..60 {
            if !self.vault.open_asks().is_empty() {
                return;
            }
            self.vault.tick_after(60_000);
        }
    }

    /// A call that must be done at the project: by the Owner (`None`) or a person.
    pub fn done<T: Serialize, O: DeserializeOwned>(&mut self, who: Option<&Person>, verb: Name, args: &T) -> O {
        self.vault.done_by(who.map(|person| person.key), verb, args, project())
    }

    pub fn refused<T: Serialize>(&mut self, who: Option<&Person>, verb: Name, args: &T) -> Refusal {
        refused(self.answer(who, verb, args, project()))
    }

    /// A task the Owner makes for `assignee`, who accepts it (a try opens), and which the Owner then fails while
    /// the try is open: the task, the TRY the accept opened, and the failed result `tasks.fail` wrote (it names no
    /// try: HEAL-TRY-OF-FAIL).
    pub fn failed_try(&mut self, assignee: &Person, line: &str) -> FailedTry {
        self.failed_try_after(assignee, line, |_, _, _| ())
    }

    /// As `failed_try`, with `while_live` run while the try is open: it is handed the task and the try.
    pub fn failed_try_after(&mut self, assignee: &Person, line: &str, while_live: impl FnOnce(&mut Heal, Id, Id)) -> FailedTry {
        let task = self.done::<_, Created>(None, pack_tasks::verbs::CREATE, &CreateArgs { assignee: Some(assignee.id), ..CreateArgs::line(line) }).task;
        let accepted: Moved = self.done(Some(assignee), pack_tasks::verbs::ACCEPT, &TaskRef { task });
        let attempt = accepted.attempt.expect("an accept opens a try");
        while_live(self, task, attempt);
        let _: Moved = self.done(None, pack_tasks::verbs::FAIL, &NoteArgs { task, text: "the seed tray flooded".into(), attempt: None });
        let result = self
            .stored()
            .into_iter()
            .find(|(key, _)| key.table == pack_tasks::kinds::RESULT && key.key.starts_with(&task.to_stored()))
            .and_then(|(key, _)| Id::from_stored(&key.key[34..]))
            .expect("the failed try's result is stored");
        FailedTry { task, attempt, result }
    }

    /// Ticks until the entry that hears has opened the case of a failed try's end (at most eight ticks): its id.
    pub fn the_case_of(&mut self, ended: Id) -> Id {
        let case = pack_self_heal::case_of_try(ended);
        for _ in 0..8 {
            self.vault.ticks(1);
            if matches!(self.answer(None, pack_self_heal::verbs::CASE_GET, &pack_self_heal::forms::CaseRef { case }, project()), CallAnswer::Done { .. }) {
                return case;
            }
        }
        panic!("no case was opened for the failed try");
    }

    /// Every row as it is stored (read after a close), with the vault open again after.
    pub fn stored(&mut self) -> Vec<(RowKey, Row)> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows
    }

    /// The tables whose stored rows hold these bytes in a key or a body; the vault is open again after.
    pub fn holding(&mut self, value: &[u8]) -> Vec<String> {
        let tables = self.vault.tables_holding(value);
        self.vault.reopen();
        tables
    }

    /// The stored rows of Memory (records and entities) of one kind of this pack.
    pub fn memory_rows_of(&mut self, kind: &Name) -> Vec<(RowKey, Row)> {
        self.stored().into_iter().filter(|(key, row)| fields_of(key, row).is_some_and(|(of, _)| &of == kind)).collect()
    }
}

/// The kind and the fields of a stored record or entity.
fn fields_of(key: &RowKey, row: &Row) -> Option<(Name, BTreeMap<String, String>)> {
    if key.table == TABLE_RECORD {
        return row.read::<RecordBody>().map(|body| (row.kind.clone(), body.fields));
    }
    (key.table == TABLE_ENTITY).then(|| row.read::<EntityBody>().map(|body| (body.kind, body.fields))).flatten()
}

/// A stored form in one field of a stored record or entity.
pub fn field<T: DeserializeOwned>(key: &RowKey, row: &Row, name: &str) -> Option<T> {
    let (_, fields) = fields_of(key, row)?;
    postcard::from_bytes(&core_pack_api::base::hex::decode_vec(fields.get(name)?)?).ok()
}

/// A finding of a retrieval miss, as a pack that noticed it would file it.
pub fn a_finding(tier: u8, case: Option<Id>) -> ObserveArgs {
    ObserveArgs {
        detector: "retrieval.miss.v1".into(),
        class: "retrieval_miss".into(),
        signal: None,
        actor_class: ActorClass::Agent,
        actor: None,
        source: SourceKind::RetrievalTelemetry,
        criticality: Criticality::Normal,
        expected: Invariant::Count(3),
        actual: Invariant::Count(0),
        delta: Invariant::Negative(-3),
        replay: ReplayCoordinate { content_hash: [7; 32], run_ref: Some("run:0001".into()), checkpoint_ref: None },
        evidence: vec![Id::of(Purpose::new("heal.tests"), &[b"receipt"])],
        valid_from: Some(core_pack_api::rows::scope::Moment(1_000)),
        tier,
        case,
    }
}
