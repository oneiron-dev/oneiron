//! The builder's acts as calls of its own program (`pack_program::builder`). They come one by one from inside the
//! vault's process, while the program runs there and its harness waits outside: so the harness lays its runner down for
//! that one program, each act is judged by the runner as the act before it left it, and the harness takes the runner back
//! when the program is over. An act tells no more than its words, and everything else is the assignment's.
//!
//! [`next`] keeps nothing between two calls. It steps the act from its beginning each time, tells it again what its
//! calls came to so far, and stops at the first call that nobody made yet.

use super::{
    Assignment, CallerPort, Id, Moment, Name, NativeToolRunner, Place, Refusal, ToolAction, Work,
    problem,
};
use pack_code_mode::forms::{encode, read};
use pack_program::builder::{Act, Asked, Change, Done, Next, Stood, Told, Words};
use pack_program::forms::{ProcessAnswer, RunArgs, RunSeen};
use serde::{Deserialize, Serialize};
use std::vec::IntoIter;

/// What one program is served from: the ask of the turn that it answers, and the runner as the harness holds it.
#[derive(Serialize, Deserialize)]
struct Laid {
    turn: Id,
    ask: u32,
    assignment: Assignment,
    work: Work,
}

/// What the acts of that program leave each other, and the harness: the work, and why acts of it were refused. A program
/// is told the word alone.
#[derive(Default, Serialize, Deserialize)]
struct Left {
    work: Work,
    refused: Vec<Refusal>,
}

impl NativeToolRunner {
    /// This runner as the acts of the program that answers the `ask`-th ask of `turn` are served from it.
    pub fn lay(&self, turn: Id, ask: u32) -> Vec<u8> {
        encode(&Laid {
            turn,
            ask,
            assignment: self.assignment.clone(),
            work: self.work.clone(),
        })
    }

    /// Takes the work over from where the acts of that program left it, when it made any: `stood` is what the vault
    /// keeps of the builder's acts. The refusals its next ask is told the reasons of, each one once.
    pub fn take_over(
        &mut self,
        turn: Id,
        ask: u32,
        stood: Option<Stood>,
    ) -> Result<Vec<Refusal>, Refusal> {
        let Some(stood) = stood.filter(|stood| (stood.turn, stood.ask) == (turn, ask)) else {
            return Ok(vec![]);
        };
        let left: Left = read(&stood.work).ok_or_else(|| problem("The work does not read"))?;
        self.work = left.work;
        Ok(left.refused)
    }

    fn act(&mut self, port: &mut dyn CallerPort, act: Act) -> Result<Done, Refusal> {
        if self.work.ended.is_some() {
            return Err(problem("The turn is ended: nothing is done after that"));
        }
        let (said, commit) = match act {
            Act::Claim => {
                self.step(port, ToolAction::Claim)?;
                ("the task is yours", None)
            }
            Act::Plan(Words { text }) => {
                self.step(port, ToolAction::Plan { text })?;
                ("the plan is kept", None)
            }
            Act::Edit(Change { before, after }) => {
                // The program verb has two strings. An empty match is never a text edit, so it can
                // carry a structured change without reinterpreting any valid replacement.
                let action = if before.is_empty() {
                    match Self::parse_action(&after)? {
                        action @ (ToolAction::DeleteFile { .. } | ToolAction::EditBatch { .. }) => {
                            action
                        }
                        _ => return Err(problem("Expected delete_file or edit_batch")),
                    }
                } else {
                    ToolAction::Edit {
                        path: None,
                        before,
                        after,
                    }
                };
                let edited = self.step(port, action)?;
                ("the edit is committed", edited.commit)
            }
            Act::Check => {
                let head = self.start_check(port)?;
                ("the check runs: the next ask tells its result", Some(head))
            }
            Act::HandIn(Words { text }) => {
                let handed = self.step(port, ToolAction::HandIn { text })?;
                ("the commit is handed in", handed.commit)
            }
            Act::End(Words { text }) => {
                self.end(port, text)?;
                ("the turn ends with this program", None)
            }
        };
        Ok(Done {
            said: said.into(),
            commit,
        })
    }
}

/// What an act does next, as `pack_program::builder` asks it: `laid` is what [`NativeToolRunner::lay`] gave. `None`: one
/// of the two does not read.
pub fn next(laid: &[u8], asked: &[u8]) -> Option<Vec<u8>> {
    let laid: Laid = read(laid)?;
    let asked: Asked = read(asked)?;
    let (turn, ask) = (laid.turn, laid.ask);
    let of_this_program = |stood: &Stood| (stood.turn, stood.ask) == (turn, ask);
    let mut left = match asked.stood.filter(of_this_program) {
        Some(stood) => read(&stood.work)?,
        None => Left {
            work: laid.work,
            refused: vec![],
        },
    };
    let mut runner = NativeToolRunner {
        assignment: laid.assignment,
        work: left.work,
    };
    let mut calls = Calls {
        builder: asked.builder,
        told: asked.told.into_iter(),
        next: None,
    };
    let end = runner.act(&mut calls, asked.act);
    if let Some(next) = calls.next {
        return Some(encode(&next));
    }
    if let Err(refusal) = &end
        && !left.refused.contains(refusal)
    {
        left.refused.push(refusal.clone());
    }
    left.work = runner.work;
    let stood = Stood {
        turn,
        ask,
        work: encode(&left),
    };
    Some(encode(&Next::Over { stood, end }))
}

/// The calls of one act: what the first of them came to is told again, and the one after them is the next to make.
struct Calls {
    builder: Id,
    told: IntoIter<Told>,
    next: Option<Next>,
}

impl Calls {
    /// Every step ends at its first refusal, so this ends the act here: its call is not made yet.
    fn ask(&mut self, next: Next) -> Refusal {
        self.next.get_or_insert(next);
        problem("The call is not made yet")
    }
}

impl CallerPort for Calls {
    fn call_verb(&mut self, verb: Name, place: Place, args: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        self.told
            .next()
            .unwrap_or_else(|| Err(self.ask(Next::Call { place, verb, args })))
    }

    /// Nothing is waited for inside an act.
    fn now(&self) -> Moment {
        Moment(0)
    }

    fn is_direct(&self) -> bool {
        true
    }

    fn replaying_run(&self) -> bool {
        !self.told.as_slice().is_empty()
    }

    fn run_now(
        &mut self,
        request: &RunArgs,
        ready: &dyn Fn() -> Result<(), Refusal>,
    ) -> Option<Result<RunSeen, Refusal>> {
        let Some(told) = self.told.next() else {
            // Asked before the run alone: once it ran, the worktree stands at another commit.
            let next = Next::Run(request.clone());
            return Some(ready().and_then(|()| Err(self.ask(next))));
        };
        Some(told.and_then(|answer| {
            let ended: ProcessAnswer = serde_json::from_slice(&answer)
                .map_err(|_| problem("What the run came to does not read"))?;
            Ok(pack_program::run_seen(request.clone(), self.builder, ended))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LandState, LandingSeen, Moved, TaskSeen, TaskState, notes, program, tasks};
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::store::RowKey;
    use pack_program::forms::{HandInArgs, Started, State, Tree};
    use pack_tasks::forms::Role;
    use proptest::prelude::*;
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Output};
    use tempfile::TempDir;

    const EXPECT: &str = "pears ok";

    fn id(word: &str) -> Id {
        Id::of(Purpose::new("native_tools.acts"), &[word.as_bytes()])
    }

    fn told(answer: &impl Serialize) -> Told {
        Ok(encode(answer))
    }

    /// The vault and the machine of one builder, as far as its acts reach them: a table with its one task, the newest
    /// run and hand-in under it, and a worktree.
    struct Desk {
        repo: TempDir,
        taken: bool,
        run: Option<RunArgs>,
        /// What the next check that is looked at comes to.
        green: bool,
        handed_in: Option<HandInArgs>,
        /// How often something was changed.
        changes: u32,
    }

    fn git(repo: &Path, words: &str) -> String {
        let mut git = Command::new("git");
        git.args(["-c", "user.name=F", "-c", "user.email=f@example.invalid"]);
        let Output { status, stdout, .. } = git
            .args(words.split(' '))
            .current_dir(repo)
            .output()
            .expect("git runs");
        assert!(status.success(), "git {words}");
        String::from_utf8(stdout).expect("text").trim_end().into()
    }

    impl Desk {
        /// A desk whose worktree says `pears 0`, and the assignment of the task there.
        fn new() -> (Desk, Assignment) {
            let repo = tempfile::tempdir().expect("a folder");
            fs::write(repo.path().join("pears"), "pears 0\n").expect("the file to change");
            for words in ["init -q -b row", "add .", "commit -q -m base"] {
                git(repo.path(), words);
            }
            let assignment = Assignment {
                task: id("task"),
                table_place: Place::whole_world(id("table")),
                work_place: Place::whole_world(id("work")),
                repo_dir: repo.path().canonicalize().expect("a path"),
                base_commit: git(repo.path(), "rev-parse HEAD"),
                branch: "row".into(),
                writable_file: "pears".into(),
                writable_files: Vec::new(),
                allow_new_files: false,
                allow_delete_files: false,
                done_command: "sh check.sh".into(),
                done_expect: EXPECT.into(),
                work_key: id("task").to_hex(),
                route: "builder".into(),
                deadline_ms: 60_000,
            };
            let desk = Desk {
                repo,
                taken: false,
                run: None,
                green: false,
                handed_in: None,
                changes: 0,
            };
            (desk, assignment)
        }

        /// One act of a program, as the pack makes it: call by call, until [`next`] says that it is over.
        fn act(
            &mut self,
            laid: &[u8],
            stood: &mut Option<Stood>,
            act: Act,
        ) -> Result<Done, Refusal> {
            let mut asked = Asked {
                builder: id("builder"),
                act,
                stood: stood.take(),
                told: vec![],
            };
            loop {
                let next = next(laid, &encode(&asked)).expect("both read");
                let told = match read(&next).expect("a next step") {
                    Next::Call { verb, args, .. } => {
                        self.call_verb(verb, Place::whole_world(id("")), args)
                    }
                    Next::Run(run) => self.edits(&run),
                    Next::Over { stood: left, end } => {
                        *stood = Some(left);
                        return end;
                    }
                };
                asked.told.push(told);
            }
        }

        /// The run of an edit, as the host makes it.
        fn edits(&mut self, run: &RunArgs) -> Told {
            self.changes += 1;
            let commit = git(self.repo.path(), "rev-parse HEAD");
            let ran = Command::new("sh")
                .args(["-c", &run.command])
                .envs(run.env.clone())
                .current_dir(&run.worktree)
                .output()
                .expect("a shell");
            let lines = |bytes: &[u8]| {
                let text = String::from_utf8_lossy(bytes);
                text.lines().map(str::to_owned).collect()
            };
            Ok(serde_json::to_vec(&ProcessAnswer {
                exit: ran.status.code(),
                millis: 1,
                out: lines(&ran.stdout),
                err: lines(&ran.stderr),
                tree: Some(Tree {
                    commit,
                    changed: false,
                }),
                fence: None,
                refused: None,
                admitted: None,
                fence_proved: false,
            })
            .expect("plain data"))
        }

        /// The newest check, over as soon as somebody looks at it.
        fn checked(&self) -> RunSeen {
            let run = self.run.clone().expect("a run");
            let commit = run.env.iter().find(|(name, _)| name == "CHECKED_COMMIT");
            let commit = commit.expect("the commit it is of").1.clone();
            let ended = ProcessAnswer {
                exit: Some(i32::from(!self.green)),
                millis: 1,
                out: self.green.then(|| EXPECT.into()).into_iter().collect(),
                err: vec![],
                tree: Some(Tree {
                    commit,
                    changed: false,
                }),
                fence: None,
                refused: None,
                admitted: None,
                fence_proved: false,
            };
            let seen = pack_program::run_seen(run, id("builder"), ended);
            RunSeen {
                receipt: Some(self.changes.to_string()),
                ..seen
            }
        }

        fn landing(&self) -> LandingSeen {
            let row = self.handed_in.clone().expect("a hand-in");
            LandingSeen {
                work: row.work,
                repo: row.repo,
                branch: row.branch,
                head: row.head,
                handed_in_by: id("builder"),
                state: LandState::HandedIn,
                reads: "handed-in".into(),
                target: None,
                remote: None,
                landed_by: None,
                machine: None,
                commit: None,
                scan: None,
                hits: vec![],
                files: vec![],
                why: None,
                receipt: None,
                after: None,
                grade: None,
                attempt: Some(id("try")),
            }
        }

        fn task(&self) -> TaskSeen {
            let taken = |who: &str| self.taken.then(|| id(who));
            TaskSeen {
                task: id("task"),
                line: "Make the pears green".into(),
                role: Role::Task,
                state: if self.taken {
                    TaskState::Taken
                } else {
                    TaskState::Assigned
                },
                ready: true,
                parent: None,
                waits_on: vec![],
                due: None,
                type_ref: None,
                owner: None,
                assignee: Some(id("builder")),
                holder: taken("builder"),
                attempt: taken("try"),
                partner: None,
                open_to_take: false,
                watch: false,
                blocked_on: vec![],
                fork: None,
                brief: None,
                result: None,
                ask: None,
                key: RowKey::new(tasks::TAKE, vec![]),
                done_at: None,
            }
        }
    }

    impl CallerPort for Desk {
        fn call_verb(&mut self, verb: Name, _: Place, args: Vec<u8>) -> Told {
            let reads = [tasks::GET, program::READ, program::LANDING].contains(&verb);
            if verb == tasks::TAKE && self.taken {
                return Err(Refusal::new(Name::new("tasks.taken"), "somebody has it"));
            }
            self.changes += u32::from(!reads);
            match verb.as_str() {
                "tasks.take" => {
                    self.taken = true;
                    told(&Moved {
                        task: id("task"),
                        state: TaskState::Taken,
                        attempt: Some(id("try")),
                    })
                }
                "tasks.get" => told(&self.task()),
                "program.run" => {
                    let run: RunArgs = read(&args).expect("a run");
                    let work = run.work.clone();
                    self.run = Some(run);
                    let state = State::Running;
                    told(&Started { work, state })
                }
                "program.read" => told(&self.checked()),
                "program.hand_in" => {
                    self.handed_in = read(&args);
                    told(&self.landing())
                }
                "program.landing" => told(&self.landing()),
                "notes.create" => told(&notes::Created {
                    note: id("note"),
                    bytes: 1,
                    pin: None,
                }),
                verb => panic!("no builder's act calls {verb}"),
            }
        }

        fn now(&self) -> Moment {
            Moment(0)
        }

        fn is_direct(&self) -> bool {
            true
        }
    }

    #[test]
    fn program_edits_replay_the_batch_and_deletion_without_running_them_again() {
        let (mut desk, mut assignment) = Desk::new();
        assignment.writable_files.push("plums".into());
        assignment.allow_new_files = true;
        assignment.allow_delete_files = true;
        let base = assignment.base_commit.clone();
        let runner = NativeToolRunner::new(assignment).unwrap();
        let laid = runner.lay(id("turn"), 1);
        let mut stood = None;
        desk.act(&laid, &mut stood, Act::Claim).unwrap();
        for after in [
            r#"{"op":"edit_batch","changes":[{"op":"create_file","path":"plums","content":"1"}]}"#,
            r#"{"op":"delete_file","path":"pears"}"#,
        ] {
            let act = Act::Edit(Change {
                before: String::new(),
                after: after.into(),
            });
            let done = desk.act(&laid, &mut stood, act).unwrap();
            assert_eq!(
                done.commit.unwrap(),
                git(desk.repo.path(), "rev-parse HEAD")
            );
        }
        assert_eq!(desk.changes, 3);
        assert_eq!(git(desk.repo.path(), "rev-parse HEAD^"), base);
        assert_eq!(git(desk.repo.path(), "ls-files"), "plums");
    }

    /// How far the work is, as the rules of the acts have it, said here once more in as few words as they take.
    #[derive(Debug, Default)]
    struct Rules {
        claimed: bool,
        edits: u32,
        checking: bool,
        passed: bool,
        /// The edited commit is handed in.
        handed: bool,
        ended: bool,
    }

    impl Rules {
        fn allow(&self, act: &Act) -> bool {
            let edited = self.edits > 0;
            !self.ended
                && match act {
                    Act::Claim => !self.claimed,
                    Act::Plan(_) => self.claimed,
                    Act::Edit(_) => self.claimed && !self.checking && !self.passed,
                    Act::Check => edited && !self.checking,
                    Act::HandIn(_) => self.passed,
                    Act::End(_) => self.passed && self.handed,
                }
        }

        fn done(&mut self, act: &Act) {
            match act {
                Act::Claim => self.claimed = true,
                Act::Plan(_) => (),
                Act::Edit(_) => (self.edits, self.handed) = (self.edits + 1, false),
                Act::Check => (self.checking, self.passed) = (true, false),
                Act::HandIn(_) => self.handed = true,
                Act::End(_) => self.ended = true,
            }
        }

        /// The act of this number, or the one that brings the work on.
        fn act(&self, number: Option<usize>) -> Act {
            let words = Words {
                text: "as it is".into(),
            };
            let on = [self.claimed, self.edits > 0, self.passed, self.handed];
            let on = [0, 2, 3, 4]
                .into_iter()
                .zip(on)
                .find_map(|(act, done)| (!done).then_some(act));
            match number.or(on).unwrap_or(5) {
                0 => Act::Claim,
                1 => Act::Plan(words),
                2 => Act::Edit(Change {
                    before: format!("pears {}", self.edits),
                    after: format!("pears {}", self.edits + 1),
                }),
                3 => Act::Check,
                4 => Act::HandIn(words),
                _ => Act::End(words),
            }
        }
    }

    /// The calls of one program, each the one that brings the work on or any of the six, and what the check that is
    /// left running comes to.
    fn a_program() -> impl Strategy<Value = (Vec<Option<usize>>, bool)> {
        let call = prop_oneof![3 => Just(None), 1 => (0..6_usize).prop_map(Some)];
        (prop::collection::vec(call, 0..6), any::<bool>())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        /// Whatever a builder's programs call, in whatever order, and however their checks end: each act is served where
        /// the work allows it and refused everywhere else, a refused one changes nothing, and a turn ends on nothing but
        /// a passed check of the very commit that is handed in.
        #[test]
        fn an_act_is_served_where_the_work_allows_it_and_nowhere_else(
            programs in prop::collection::vec(a_program(), 1..7),
        ) {
            let (mut desk, assignment) = Desk::new();
            let mut runner = NativeToolRunner::new(assignment).expect("an assignment");
            let (mut rules, mut stood) = (Rules::default(), None);
            for (ask, (calls, green)) in (1..).zip(programs) {
                let laid = runner.lay(id("turn"), ask);
                // What an earlier program left is in the vault still, and is not this one's.
                for call in calls {
                    let act = rules.act(call);
                    let (allowed, before) = (rules.allow(&act), desk.changes);
                    let end = desk.act(&laid, &mut stood, act.clone());
                    prop_assert_eq!(end.is_ok(), allowed, "{:?}: {:?} of {:?}", end, act, rules);
                    if allowed {
                        rules.done(&act);
                    } else {
                        prop_assert_eq!(desk.changes, before, "{:?} of {:?}", act, rules);
                    }
                }
                runner.take_over(id("turn"), ask, stood.clone()).expect("the work reads");
                let ended = runner.ended();
                prop_assert_eq!(ended.is_some(), rules.ended);
                if let Some((_, checked, handed)) = ended {
                    let head = git(desk.repo.path(), "rev-parse HEAD");
                    let row = desk.handed_in.as_ref().map(|row| &row.head);
                    prop_assert_eq!(row, Some(&head));
                    prop_assert_eq!(handed.commit.as_ref(), Some(&head));
                    prop_assert_eq!(checked.commit.as_ref(), Some(&head));
                    prop_assert_eq!(checked.check_passed, Some(true));
                    break;
                }
                desk.green = green;
                let followed = runner.follow_check(&mut desk);
                prop_assert_eq!(followed.is_some(), rules.checking);
                if let Some(checked) = followed {
                    prop_assert_eq!(checked.expect("a run that ended").ok, green);
                    (rules.checking, rules.passed) = (false, green);
                }
            }
        }
    }
}
