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
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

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

/// The same task, its result accepted by `reviewer`.
pub fn reviewed(create: CreateArgs, reviewer: &LetIn) -> ReviewedCreateArgs {
    let reviewer = Some(who(reviewer));
    ReviewedCreateArgs {
        reviewer,
        ..create.into()
    }
}

/// A wake as the pack that keeps them stores it: a stored row reads only as every field of its form.
#[derive(Serialize, Deserialize)]
struct Wake {
    wake: Id,
    agent: Id,
    cause: forms_dispatch::Cause,
    line: Option<RowKey>,
    class: Option<u8>,
    job: Option<u8>,
    from: Option<RowKey>,
    woken_by: Id,
    woken_at: Moment,
    place: Place,
}

#[derive(Serialize, Deserialize)]
enum Cursor {
    Wake(Wake),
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

    /// The same beside the pack that keeps the wakes. Each wake is this pack's own act under its standing Grant:
    /// in a vault as made it goes with no ask; under an Owner's row that asks, it waits for a yes of the members who
    /// hold the power to wake first and then of the Owner.
    pub fn beside_wakes() -> Tasks {
        let (declaration, body) = (
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        );
        Tasks::of(Build::default().with_pack(declaration, body))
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

    pub fn create_reviewed(&mut self, args: &ReviewedCreateArgs) -> Id {
        let made: Created = self.call(None, verbs::CREATE, args);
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

    /// The task and what its read says of its review.
    pub fn get_reviewed(&mut self, who: Who, task: Id) -> (TaskSeen, TaskReview) {
        self.call(who, verbs::GET, &of(task))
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

    /// The wakes that stand once the machine has done what it owes, in the order they were made: who is woken, and
    /// the task the wake names.
    pub fn wakes(&mut self) -> Vec<(Id, Id)> {
        self.v.ticks(9);
        let mut rows = self.v.rows_and_reopen();
        rows.retain(|(key, _)| key.table == pack_agent_dispatch::kinds::CURSOR);
        let read = |(_, row): (RowKey, Row)| row.read_in_form().unwrap();
        let mut wakes: Vec<Wake> = rows
            .into_iter()
            .map(read)
            .map(|Cursor::Wake(wake)| wake)
            .collect();
        wakes.sort_by_key(|wake| wake.woken_at);
        let task = |from: Option<RowKey>| Id::from_stored(&from.unwrap().key).unwrap();
        wakes
            .into_iter()
            .map(|wake| (wake.agent, task(wake.from)))
            .collect()
    }

    /// The ids of the asks that stand with the Owner (`None`) or with a member now: those whose ladder reached them.
    pub fn asks_of(&mut self, who: Who) -> Vec<Id> {
        let asks = match who {
            Some(member) => self.v.open_asks_at(&member.key, project()),
            None => self.v.open_asks(),
        };
        asks.iter().map(|ask| ask.ask.id()).collect()
    }

    /// The pack's rows as they are stored.
    pub fn stored(&mut self) -> Vec<(RowKey, Row)> {
        let mut rows = self.v.rows_and_reopen();
        rows.retain(|(key, _)| key.table.is_under(&pack_tasks::PACK));
        rows
    }
}
