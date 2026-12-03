//! The vault the tests share: rooted, opened through the base host, with the REAL tasks pack, the REAL
//! agent-definitions pack, the fixture of `dispatch.spawn` and this pack, each installed by the core's verb and one tick. Every row is written through a
//! verb and nothing is lifted by hand.

use super::dispatch_fixture;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_secret::KeyHandle;
use pack_work_planning::forms::{Applied, Choices, Cut, CutArgs, PlanRef, PlanSeen, TaskSpec};
use pack_work_planning::{body, declaration, verbs};
use proofs_host::{Build, Vault, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The project the plans of a test live in.
pub fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("plan.tests"), &[b"project"]))
}

/// Another place of the vault, where a second reader holds a member's role.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("plan.tests"), &[b"elsewhere"]))
}

/// The need the tests' plans freeze for their children.
pub fn need() -> Name {
    Name::new("dispatch.need.work")
}

/// A made-up agent definition's id.
pub fn definition(label: &str) -> Id {
    Id::of(Purpose::new("plan.tests"), &[b"definition", label.as_bytes()])
}

pub struct Plans {
    pub vault: Vault,
    /// The line each payer's launches are quoted on, opened by the Owner when that payer first launches.
    lines: std::collections::BTreeMap<Id, Id>,
}

/// What the tests' launches quote, in the line's unit: three runs at the forecast's prior of 8,000.
pub const QUOTE: u64 = 24_000;

/// The unit of a launch's quote: the payer's line's own.
pub fn unit() -> proofs_host::Unit {
    proofs_host::Unit::new(proofs_host::UnitClass::Cash, Name::new("line.unit_of_payer"))
}

/// A member let in: their id as the pack's rows name them, and the key that proves their calls.
#[derive(Clone, Copy)]
pub struct Member {
    pub id: Id,
    pub key: KeyHandle,
}

impl Plans {
    /// Installed and ready with no step by hand: open, install, one tick each.
    pub fn open() -> Plans {
        let build = Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(pack_agent_definitions::declaration(), pack_agent_definitions::body())
            .with_pack(dispatch_fixture::declaration(), dispatch_fixture::body())
            .with_pack(declaration(), body());
        let mut vault = Vault::open(build);
        vault.install(&pack_tasks::declaration());
        vault.install(&pack_agent_definitions::declaration());
        vault.install(&dispatch_fixture::declaration());
        vault.install(&declaration());
        Plans { vault, lines: std::collections::BTreeMap::new() }
    }

    pub fn member(&mut self, label: &str, at: Option<Place>) -> Member {
        let let_in = self.vault.let_in(label, at);
        Member { id: let_in.person.into(), key: let_in.key }
    }

    /// A member of the project whose Grant of the Owner's also names these powers, at the project (the core's own verb).
    pub fn member_with(&mut self, label: &str, powers: &[Name]) -> Member {
        let member = self.member(label, None);
        self.vault.give(Holder::person(member.id), Some(core_pack_api::decls::grant::roles::MEMBER), powers, Reach::At(project()));
        member
    }

    /// The project's lead: a member the Owner gives the lead's powers (the cut, the launch, the team). No role of
    /// the core's names a project's lead, so no preset of the pack gives them (the notes name the need).
    pub fn lead(&mut self, label: &str) -> Member {
        self.member_with(label, verbs::WRITES)
    }

    /// A member of a team: a member of the project the Owner lets vote and hand in a result.
    pub fn team_member(&mut self, label: &str) -> Member {
        self.member_with(label, &[verbs::TEAM_VOTE, verbs::TEAM_SUBMIT])
    }

    /// A call at the project that must be done: by the Owner (`None`) or a member.
    pub fn done<T: Serialize, O: DeserializeOwned>(&mut self, who: Option<&Member>, verb: Name, args: &T) -> O {
        let answer = self.answer(who, verb.clone(), args, project());
        proofs_host::decode(&proofs_host::done(answer, &verb).0)
    }

    /// The caller's own line with room for every quote of the tests, opened by the Owner at the project.
    pub fn line_of(&mut self, who: Option<&Member>) -> Id {
        let payer = who.map_or_else(|| self.vault.owner_person().into(), |member| member.id);
        if let Some(line) = self.lines.get(&payer) {
            return *line;
        }
        let line = self.vault.open_line_with_cap(core_pack_api::decls::people::PersonId(payer), unit(), project(), 1_000_000).0;
        self.lines.insert(payer, line);
        line
    }

    /// One call. A launch makes money leave: its frame names the quote and the caller's line.
    pub fn answer<T: Serialize>(&mut self, who: Option<&Member>, verb: Name, args: &T, place: Place) -> CallAnswer {
        let mut frame = core_pack_api::ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..Default::default() };
        if verb == verbs::LAUNCH {
            frame.payer = Some(self.line_of(who));
            frame.amount = Some(QUOTE);
        }
        self.vault.call(who.map(|member| member.key), verb, frame, place)
    }

    /// A call at the project that must be refused: its refusal.
    pub fn refused<T: Serialize>(&mut self, who: Option<&Member>, verb: Name, args: &T) -> Refusal {
        refused(self.answer(who, verb, args, project()))
    }

    /// An agent definition saved through the real agent-definitions pack, at the project: its id.
    pub fn saved_definition(&mut self, name: &str) -> Id {
        self.saved_definition_at(name, project())
    }

    pub fn saved_definition_at(&mut self, name: &str, place: Place) -> Id {
        use pack_agent_definitions::forms::{Bound, Definition, SaveArgs, Saved};
        let fields = Definition { name: name.into(), description: "a made-up definition of the tests".into(), instructions: "Do the step.".into(), skills: Vec::new(), connectors: Vec::new(), models: Vec::new(), voice: None, persona_hole: None, seat: None, bound: Bound::default(), dials: Vec::new() };
        self.vault.owner::<_, Saved>(pack_agent_definitions::verbs::SAVE, &SaveArgs { definition: None, after: None, fields }, place).made.definition
    }

    /// The Owner assigns a task to himself, accepts it and finishes it with a result: the real tasks pack's own moves.
    pub fn finish(&mut self, task: Id) {
        use pack_tasks::forms::{AssignArgs, FinishArgs, Moved, TaskRef};
        let owner: Id = self.vault.owner_person().into();
        let _: Moved = self.done(None, pack_tasks::verbs::ASSIGN, &AssignArgs { task, to: owner });
        let _: Moved = self.done(None, pack_tasks::verbs::ACCEPT, &TaskRef { task });
        let _: Moved = self.done(None, pack_tasks::verbs::FINISH, &FinishArgs { task, attempt: None, result: "done as asked".into(), behind: None, judged: None });
    }

    /// A task made through the real tasks pack.
    pub fn task(&mut self, who: Option<&Member>, line: &str, role: pack_tasks::forms::Role) -> Id {
        let args = pack_tasks::forms::CreateArgs { role, ..pack_tasks::forms::CreateArgs::line(line) };
        self.done::<_, pack_tasks::forms::Created>(who, pack_tasks::verbs::CREATE, &args).task
    }

    pub fn task_seen(&mut self, task: Id) -> pack_tasks::forms::TaskSeen {
        self.done(None, pack_tasks::verbs::GET, &pack_tasks::forms::TaskRef { task })
    }

    pub fn cut(&mut self, who: Option<&Member>, args: &CutArgs) -> Id {
        self.done::<_, Cut>(who, verbs::CUT, args).plan
    }

    pub fn apply(&mut self, who: Option<&Member>, plan: Id) -> Applied {
        self.done(who, verbs::APPLY, &PlanRef { plan })
    }

    pub fn plan(&mut self, who: Option<&Member>, plan: Id) -> PlanSeen {
        self.done(who, verbs::GET, &PlanRef { plan })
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

    /// How many stored rows of these tables there are (by the table's name, or the row's kind for Memory's tables).
    pub fn rows_of(&mut self, what: &str) -> usize {
        self.stored().into_iter().filter(|(key, row)| key.table.as_str() == what || row.kind.as_str() == what).count()
    }
}

/// One task of a cut: its key, its line and the keys it waits on.
pub fn spec(key: &str, line: &str, waits_on: &[&str]) -> TaskSpec {
    TaskSpec { key: key.into(), line: line.into(), objective: format!("reach: {line}"), done_means: vec![format!("{key} is checked")], read_first: Vec::new(), waits_on: waits_on.iter().map(|k| (*k).to_owned()).collect(), type_ref: None, assignee: None, definition: None }
}

/// A cut of these tasks under a title, with the solo shape.
pub fn cut_of(title: &str, goal: Option<Id>, specs: Vec<TaskSpec>) -> CutArgs {
    CutArgs { title: title.into(), goal, role: if goal.is_some() { pack_work_planning::forms::tasks::Role::Milestone } else { pack_work_planning::forms::tasks::Role::Task }, specs, choices: Choices { shape: "solo".into(), models: Vec::new(), width: 1 }, budget_ask: None, written_from: Vec::new(), need: Some(need()) }
}

/// The key of a task's entity row, as the core's erase takes it.
pub fn task_row(task: Id) -> RowKey {
    RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, task)
}
