//! A project's tasks in a rooted vault, and the people who make, take and answer them.
#![allow(dead_code)]

use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_tasks::forms::*;
use pack_tasks::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub const HOUR: u64 = 3_600_000;

pub fn id(what: &str) -> Id {
    Id::of(Purpose::new("tasks.tests"), &[what.as_bytes()])
}

pub fn project() -> Place {
    Place::whole_world(id("project"))
}

pub fn elsewhere() -> Place {
    Place::whole_world(id("elsewhere"))
}

pub fn bytes(args: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(args).unwrap()
}

pub fn frame(args: Vec<u8>) -> ActInput {
    ActInput {
        args,
        ..ActInput::default()
    }
}

pub struct Tasks {
    pub v: Vault,
}

/// Who calls: the Owner (`None`) or a member.
pub type Who<'a> = Option<&'a LetIn>;

pub fn who(member: &LetIn) -> Id {
    member.person.into()
}

/// A move's own words on a task.
pub fn note(task: Id, text: &str) -> NoteArgs {
    NoteArgs::new(task, text)
}

pub fn of(task: Id) -> TaskRef {
    TaskRef { task }
}

pub fn open(line: &str) -> CreateArgs {
    let open_to_take = Some(true);
    CreateArgs {
        open_to_take,
        ..CreateArgs::line(line)
    }
}

pub fn given(line: &str, to: &LetIn) -> CreateArgs {
    let assignee = Some(who(to));
    CreateArgs {
        assignee,
        ..CreateArgs::line(line)
    }
}

pub fn result(task: Id, attempt: Option<Id>, text: &str) -> FinishArgs {
    FinishArgs {
        task,
        attempt,
        result: text.into(),
        behind: None,
        judged: None,
    }
}

/// A question to these people with these options, until `until`, settled as `decide` says; silence holds.
pub fn question(
    options: &[&str],
    asked: &[Id],
    decide: Option<Decide>,
    until: Option<Moment>,
) -> AskSpec {
    let option = |id: &&str| AskOption {
        id: id.to_string(),
        then: format!("take {id}"),
    };
    AskSpec {
        what: "Which route?".into(),
        options: options.iter().map(option).collect(),
        rec: None,
        who: asked.to_vec(),
        need: 0,
        decide,
        until,
        default: DefaultBranch::Hold,
        consult: false,
        about: None,
    }
}

pub fn says(ask: Id, option: &str, evidence: Vec<Id>, text: Option<&str>) -> AnswerArgs {
    AnswerArgs {
        ask,
        option: option.into(),
        evidence,
        text: text.map(String::from),
    }
}

impl Tasks {
    pub fn open() -> Tasks {
        Tasks::of(Build::default())
    }

    /// The same beside the packs of `build`.
    pub fn of(build: Build) -> Tasks {
        let others = build.compiled.clone();
        let mut v = Vault::open(build.with_pack(declaration(), body()));
        for pack in others.iter().chain([&declaration()]) {
            v.install(pack);
        }
        Tasks { v }
    }

    pub fn member(&mut self, label: &str) -> LetIn {
        self.v.let_in(label, Some(project()))
    }

    pub fn call<T: Serialize, O: DeserializeOwned>(&mut self, who: Who, verb: Name, args: &T) -> O {
        let key = who.map(|who| who.key);
        self.v.done_by(key, verb, args, project())
    }

    pub fn moved<T: Serialize>(&mut self, who: Who, verb: Name, args: &T) -> Moved {
        self.call(who, verb, args)
    }

    /// The word a call is refused with.
    #[track_caller]
    pub fn no<T: Serialize>(&mut self, who: Who, verb: Name, args: &T) -> Name {
        let answer = match who {
            Some(who) => self.v.call_as(&who.key, verb, args, project()),
            None => self.v.owner_answer(verb, args, project()),
        };
        refused(answer).word
    }

    pub fn create(&mut self, who: Who, args: &CreateArgs) -> Id {
        let made: Created = self.call(who, verbs::CREATE, args);
        made.task
    }

    pub fn ask(&mut self, spec: AskSpec) -> Id {
        let asked: Asked = self.call(None, verbs::ASK, &AskArgs { task: None, spec });
        asked.ask
    }

    pub fn steer(&mut self, args: &SteerArgs) -> Steered {
        self.call(None, verbs::STEER, args)
    }

    pub fn get(&mut self, task: Id) -> TaskSeen {
        self.call(None, verbs::GET, &of(task))
    }

    pub fn state(&mut self, task: Id) -> TaskState {
        self.get(task).state
    }

    pub fn tries(&mut self, who: Who, task: Id) -> TriesSeen {
        self.call(who, verbs::TRIES, &of(task))
    }

    pub fn list(&mut self, who: Who, args: &ListArgs) -> Vec<Id> {
        let seen: TasksSeen = self.call(who, verbs::LIST, args);
        seen.tasks.into_iter().map(|(_, seen)| seen.task).collect()
    }

    /// What may be taken now, in the table's order.
    pub fn ready(&mut self) -> Vec<Id> {
        let ready_only = true;
        let args = ListArgs {
            ready_only,
            ..ListArgs::default()
        };
        self.list(None, &args)
    }

    /// The pack's rows as they are stored.
    pub fn stored(&mut self) -> Vec<(RowKey, Row)> {
        let mut rows = self.v.rows_and_reopen();
        rows.retain(|(key, _)| key.table.is_under(&pack_tasks::PACK));
        rows
    }
}
