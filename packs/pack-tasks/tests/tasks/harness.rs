//! The vault the tests share: rooted, opened through the base host, with the tasks pack installed by the core's
//! verb and one tick. Every row is written through a verb, and nothing is lifted by hand. Two tests GIVE A GRANT BY
//! HAND with the set-up's own `give` (the one `member` itself uses for a role), each to the one who must then be
//! refused or shown nothing: sentence 8 (a member is given `setting.set`, so that the risky mark is what stops her)
//! and sentence 5's board half (a reader is given the board's power to build a frame and no read at the project).

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use core_secret::KeyHandle;
use pack_tasks::forms::{AskArgs, AskOption, AskSpec, Asked, CreateArgs, Created, DefaultBranch, Moved, TaskRef, TaskSeen, TasksSeen};
use pack_tasks::{body, declaration, kinds, verbs};
use proofs_host::{Build, Vault, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The project the tasks of a test live in.
pub fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("tasks.tests"), &[b"project"]))
}

/// Another place of the vault, where a second reader holds a member's role.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("tasks.tests"), &[b"elsewhere"]))
}

pub const HOUR_MS: u64 = 3_600_000;

pub struct Tasks {
    pub vault: Vault,
}

/// A member let in: their id as the pack's rows name them, and the key that proves their calls.
#[derive(Clone, Copy)]
pub struct Member {
    pub id: Id,
    pub key: KeyHandle,
}

impl Tasks {
    /// Installed and ready with no step by hand: open, install, one tick.
    pub fn open() -> Tasks {
        let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
        vault.install(&declaration());
        Tasks { vault }
    }

    /// The same vault with the board pack itself, which asks this pack's entry for its section through its port.
    pub fn open_with_the_board() -> Tasks {
        let mut vault = Vault::open(Build::default().with_pack(pack_context_board::declaration(), pack_context_board::body()).with_pack(declaration(), body()));
        vault.install(&pack_context_board::declaration());
        vault.install(&declaration());
        Tasks { vault }
    }

    /// The same vault with the fixture that fills the tracker's port.
    pub fn open_with_a_tracker() -> Tasks {
        use super::tracker_filler;
        let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(tracker_filler::declaration(), tracker_filler::body()));
        vault.install(&declaration());
        vault.install(&tracker_filler::declaration());
        Tasks { vault }
    }

    /// The same vault with the tracker fixture and the proofs host's calling pack, which reads and calls `tasks.revise`.
    pub fn open_with_a_tracker_and_a_caller() -> Tasks {
        use super::tracker_filler;
        use proofs_host::calling_pack::calling;
        let (mut caller, calls) = calling(pack_tasks::verbs::REVISE);
        // The calling pack asks to read too, so that its act sees the task and meets the owner's check; its body is
        // pinned to the declaration it is installed with.
        caller.grant_asked.powers.insert(core_pack_api::decls::grant::powers::READ);
        let caller_body = CallingAndReading(caller.clone(), calls);
        let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(tracker_filler::declaration(), tracker_filler::body()).with_pack(caller.clone(), caller_body));
        vault.install(&declaration());
        vault.install(&tracker_filler::declaration());
        vault.install(&caller);
        Tasks { vault }
    }

    /// The same vault with the fixture that hears `tasks.report` and reads the live try with `tasks.get`.
    pub fn open_with_a_report_hearer() -> Tasks {
        use super::report_hearer;
        let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(report_hearer::declaration(), report_hearer::body()));
        vault.install(&declaration());
        vault.install(&report_hearer::declaration());
        Tasks { vault }
    }

    /// What the tracker's fixture keeps of a task, as it is stored.
    pub fn told(&mut self, task: Id) -> Option<super::tracker_filler::Told> {
        let key = super::tracker_filler::told_key(task);
        self.stored().into_iter().find(|(row_key, _)| row_key == &key).and_then(|(_, row)| row.read())
    }

    pub fn member(&mut self, label: &str, at: Option<Place>) -> Member {
        let let_in = self.vault.let_in(label, at);
        Member { id: let_in.person.into(), key: let_in.key }
    }

    /// An AGENT of the vault let in as a member of a place: what it writes is written as a model's output.
    pub fn agent(&mut self, label: &str, at: Place) -> Member {
        let let_in = self.vault.let_in_agent(label, Some(at));
        Member { id: let_in.person.into(), key: let_in.key }
    }

    /// A call that must be done: by the Owner (`None`) or a member.
    pub fn done<T: Serialize, O: DeserializeOwned>(&mut self, who: Option<&Member>, verb: Name, args: &T) -> O {
        self.vault.done_by(who.map(|member| member.key), verb, args, project())
    }

    pub fn answer<T: Serialize>(&mut self, who: Option<&Member>, verb: Name, args: &T, place: Place) -> CallAnswer {
        match who {
            Some(member) => self.vault.call_as(&member.key, verb, args, place),
            None => self.vault.owner_answer(verb, args, place),
        }
    }

    /// A call that must be refused: its refusal.
    pub fn refused<T: Serialize>(&mut self, who: Option<&Member>, verb: Name, args: &T) -> Refusal {
        refused(self.answer(who, verb, args, project()))
    }

    pub fn create(&mut self, who: Option<&Member>, args: &CreateArgs) -> Id {
        self.done::<_, Created>(who, verbs::CREATE, args).task
    }

    pub fn get(&mut self, who: Option<&Member>, task: Id) -> TaskSeen {
        self.done(who, verbs::GET, &TaskRef { task })
    }

    pub fn moved<T: Serialize>(&mut self, who: Option<&Member>, verb: Name, args: &T) -> Moved {
        self.done(who, verb, args)
    }

    pub fn list(&mut self, who: Option<&Member>) -> TasksSeen {
        self.done(who, verbs::LIST, &pack_tasks::forms::ListArgs::default())
    }

    /// A yes-or-no ask to these people, settled by the first answer, until one hour from now, default "hold".
    pub fn ask_first(&mut self, who: Option<&Member>, what: &str, asked: &[Id]) -> Id {
        let spec = yes_or_no(what, asked, Some(Moment(self.vault.now() + HOUR_MS)));
        self.done::<_, Asked>(who, verbs::ASK, &AskArgs { task: None, spec }).ask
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

    /// How many rows of Setting's list of changes (`setting.change`) name this key.
    pub fn changes_naming(&mut self, key: &str) -> usize {
        self.stored().into_iter().filter(|(row_key, row)| row_key.table.as_str() == "setting.change" && (proofs_host::holds(&row.body, key.as_bytes()) || proofs_host::holds(&row_key.key, key.as_bytes()))).count()
    }

    /// How many stored rows the pack's own tables hold.
    pub fn pack_rows(&mut self) -> usize {
        self.stored().into_iter().filter(|(key, _)| key.table.as_str().starts_with("tasks.")).count()
    }

    /// The bodies of the stored settlement rows that hang on this ask.
    pub fn settlement_bytes(&mut self, ask: Id) -> Vec<Vec<u8>> {
        self.stored().into_iter().filter(|(key, _)| key.table == kinds::SETTLEMENT && key.key.starts_with(&ask.to_stored())).map(|(_, row)| row.body).collect()
    }

    /// The stored rows of the one settlement table that hang on this ask.
    pub fn settlements(&mut self, ask: Id) -> usize {
        self.stored().into_iter().filter(|(key, _)| key.table == kinds::SETTLEMENT && key.key.starts_with(&ask.to_stored())).count()
    }
}

pub fn yes_or_no(what: &str, asked: &[Id], until: Option<Moment>) -> AskSpec {
    let option = |id: &str, then: &str| AskOption { id: id.to_string(), then: then.to_string() };
    AskSpec { what: what.to_string(), options: vec![option("yes", "the work goes on"), option("no", "the work stops")], rec: None, who: asked.to_vec(), need: 0, decide: Some(pack_tasks::forms::Decide::First), until, default: DefaultBranch::Hold, consult: false, about: None }
}

/// The key of a task's entity row, as the core's erase and delete take it.
pub fn task_row(task: Id) -> RowKey {
    RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, task)
}

pub fn hex(id: Id) -> String {
    id.to_hex()
}

/// The stored rows of one of the pack's own tables that hang on this task, each read in its stored form.
pub fn hanging<T: Serialize + DeserializeOwned>(rows: &[(RowKey, Row)], table: &Name, task: Id) -> Vec<T> {
    rows.iter().filter(|(key, _)| &key.table == table && key.key.starts_with(&task.to_stored())).filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect()
}

/// The proofs host's calling pack, installed with a declaration that also asks to read: its body, pinned to it.
pub struct CallingAndReading(core_pack_api::Declaration, proofs_host::calling_pack::CallingPack);

impl core_pack_api::CompiledBody for CallingAndReading {
    fn pin(&self) -> core_pack_api::Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &core_pack_api::ActContext, view: &dyn core_pack_api::rows::store::View, input: &[u8], core: &dyn core_pack_api::CoreCalls) -> Result<core_pack_api::Answer, Refusal> {
        self.1.call(name, cx, view, input, core)
    }

    fn hook(&self, hook: &Name, cx: &core_pack_api::ActContext, view: &dyn core_pack_api::rows::store::View, point: &core_pack_api::HookPoint) -> Result<Vec<core_pack_api::HookOutcome>, Refusal> {
        self.1.hook(hook, cx, view, point)
    }
}
