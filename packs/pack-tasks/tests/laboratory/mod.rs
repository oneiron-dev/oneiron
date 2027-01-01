//! A project's tasks in a rooted vault, and the people who make, take and answer them.
#![allow(dead_code)]

use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_tasks::forms::*;
use pack_tasks::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, openings::plain, refused};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fmt::Debug;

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

pub fn frame(args: Vec<u8>) -> ActInput {
    ActInput {
        args,
        ..ActInput::default()
    }
}

pub struct Tasks {
    pub v: Vault,
    pub place: Place,
}

/// Who calls: the Owner (`None`) or a member.
pub type Who<'a> = Option<&'a LetIn>;

pub fn who(member: &LetIn) -> Id {
    member.person.into()
}

pub fn give(task: Id, to: &LetIn) -> AssignArgs {
    AssignArgs { task, to: who(to) }
}

pub fn of(task: Id) -> TaskRef {
    TaskRef { task }
}

pub fn close(task: Id, reason: &str) -> SteerArgs {
    SteerArgs::Close {
        task,
        reason: reason.into(),
    }
}

pub fn reopen(task: Id, left: &str) -> SteerArgs {
    SteerArgs::Reopen {
        task,
        left: left.into(),
    }
}

pub fn unchanged(task: Id) -> SteerChange {
    SteerChange {
        task,
        line: None,
        objective: None,
        done_means: None,
        waits_on: None,
        open_to_take: None,
        short_name: None,
    }
}

pub fn open(line: &str) -> CreateArgs {
    CreateArgs {
        open_to_take: Some(true),
        ..CreateArgs::line(line)
    }
}

pub fn given(line: &str, to: &LetIn) -> CreateArgs {
    CreateArgs {
        assignee: Some(who(to)),
        ..CreateArgs::line(line)
    }
}

pub fn reviewed(create: CreateArgs, reviewer: &LetIn) -> ReviewedCreateArgs {
    ReviewedCreateArgs {
        reviewer: Some(who(reviewer)),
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

pub fn consult(what: &str, who: Id, context: Vec<Id>, until: Option<Moment>) -> ConsultArgs {
    ConsultArgs {
        task: None,
        what: what.into(),
        context,
        who,
        until,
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

    pub fn beside_wakes() -> Tasks {
        Tasks::of(Build::default().with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        ))
    }

    pub fn automatic_wakes() -> Tasks {
        let mut t = Self::beside_wakes();
        t.v.never_ask_for_reversible_work();
        t
    }

    pub fn of(build: Build) -> Tasks {
        let others = build.compiled.clone();
        let mut v = Vault::open(build.with_pack(declaration(), body()));
        for pack in others.iter().chain([&declaration()]) {
            v.install(pack);
        }
        Tasks {
            v,
            place: project(),
        }
    }

    pub fn in_project(mut self, name: &str) -> Self {
        self.place = self.v.start_project(name, id("world"));
        self
    }

    pub fn member(&mut self, label: &str) -> LetIn {
        self.v.let_in(label, Some(self.place))
    }

    pub fn with_members<const N: usize>(mut self, labels: [&str; N]) -> (Self, [LetIn; N]) {
        let members = labels.map(|label| self.member(label));
        (self, members)
    }

    pub fn named_agent(&mut self, label: &str) -> LetIn {
        let agent = self.v.let_in_agent(label, Some(self.place));
        self.v.name_agent(agent.person);
        agent
    }

    pub fn grant(&mut self, member: &LetIn, power: Name) {
        let holder = Holder::person(member.person);
        self.v.give(holder, None, &[power], Reach::At(self.place));
    }

    pub fn call<T: Serialize, O: DeserializeOwned>(&mut self, who: Who, verb: Name, args: &T) -> O {
        let key = who.map(|who| who.key);
        self.v.done_by(key, verb, args, self.place)
    }

    pub fn moved<T: Serialize>(&mut self, who: Who, verb: Name, args: &T) -> Moved {
        self.call(who, verb, args)
    }

    #[track_caller]
    pub fn begin(&mut self, who: Who, verb: Name, task: Id) -> Id {
        let moved = self.moved(who, verb, &of(task));
        assert_eq!((moved.task, moved.state), (task, TaskState::Taken));
        moved.attempt.expect("new attempt")
    }

    #[track_caller]
    pub fn finish(&mut self, holder: &LetIn, task: Id, attempt: Id, text: &str, state: TaskState) {
        let args = result(task, Some(attempt), text);
        let moved = self.moved(Some(holder), verbs::FINISH, &args);
        assert_eq!(
            (moved.task, moved.state, moved.attempt),
            (task, state, Some(attempt))
        );
    }

    #[track_caller]
    pub fn hand_in(&mut self, holder: &LetIn, task: Id, text: &str, state: TaskState) -> Id {
        let attempt = self.begin(Some(holder), verbs::ACCEPT, task);
        self.finish(holder, task, attempt, text, state);
        attempt
    }

    #[track_caller]
    pub fn refuses(&mut self, who: Who, verb: Name, args: &(impl Serialize + Debug), word: Name) {
        let key = who.map(|p| p.key);
        let answer = self.v.call(key, verb.clone(), plain(args), self.place);
        assert_eq!(refused(answer).word, word, "{verb} {args:?}");
    }

    #[track_caller]
    pub fn moves_to(&mut self, who: Who, verb: Name, args: &impl Serialize, state: TaskState) {
        assert_eq!(self.moved(who, verb, args).state, state);
    }

    pub fn create(&mut self, who: Who, args: &impl Serialize) -> Id {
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

    pub fn ready(&mut self) -> Vec<Id> {
        let args = ListArgs {
            ready_only: true,
            ..Default::default()
        };
        self.list(None, &args)
    }

    pub fn wakes(&mut self) -> Vec<(Id, Id)> {
        self.v.ticks(9);
        let mut wakes = Vec::new();
        for (key, row) in self.v.rows_and_reopen() {
            if key.table == pack_agent_dispatch::kinds::CURSOR {
                let Cursor::Wake(wake) = row.read_in_form().unwrap();
                let task = Id::from_stored(&wake.from.unwrap().key).unwrap();
                wakes.push((wake.woken_at, (wake.agent, task)));
            }
        }
        wakes.sort_by_key(|(at, _)| *at);
        wakes.into_iter().map(|(_, wake)| wake).collect()
    }

    pub fn asks_of(&mut self, who: Who) -> Vec<Id> {
        let asks = match who {
            Some(member) => self.v.open_asks_at(&member.key, self.place),
            None => self.v.open_asks(),
        };
        asks.iter().map(|ask| ask.ask.id()).collect()
    }

    pub fn stored(&mut self) -> Vec<(RowKey, Row)> {
        let mut rows = self.v.rows_and_reopen();
        rows.retain(|(key, _)| key.table == TABLE_ENTITY || key.table.is_under(&pack_tasks::PACK));
        rows
    }
}
