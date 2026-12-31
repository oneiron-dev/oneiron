//! A runner belongs to one assignment and one enrolled caller. Supply the same caller's
//! port throughout. Assignment data (especially the done command) comes from the host,
//! never from a tool action. The process port must carry only git and private scratch.
//! A builder that acts by programs meets the same runner behind its own calls: see `acts`.
mod acts;
mod bridge;
mod repo;
mod runs;

pub use acts::next;
pub use bridge::call;
use core_pack_api::rows::memory::Source;
use pack_code_mode::forms::RunAnswer;
use pack_notes::forms as notes;
use pack_program::{
    forms::{HandInArgs, LandState, LandingSeen, RunArgs, RunSeen},
    verbs as program,
};
use pack_tasks::{
    forms::{Moved, TaskRef, TaskSeen, TaskState},
    verbs as tasks,
};

use core_pack_api::base::{
    fingerprint::Id,
    register::{Name, Refusal},
};
use core_pack_api::rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub task: Id,
    pub table_place: Place,
    pub work_place: Place,
    pub repo_dir: PathBuf,
    pub base_commit: String,
    pub branch: String,
    pub writable_file: String,
    /// Additional files or directory prefixes (ending in `/`) assigned by the host.
    #[serde(default)]
    pub writable_files: Vec<String>,
    #[serde(default)]
    pub allow_new_files: bool,
    #[serde(default)]
    pub allow_delete_files: bool,
    pub done_command: String,
    pub done_expect: String,
    pub work_key: String,
    pub route: String,
    pub deadline_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ToolAction {
    Claim,
    Plan {
        text: String,
    },
    Edit {
        #[serde(default)]
        path: Option<String>,
        before: String,
        after: String,
    },
    CreateFile {
        path: String,
        content: String,
    },
    DeleteFile {
        path: String,
    },
    EditBatch {
        changes: Vec<FileChange>,
    },
    Check,
    HandIn {
        text: String,
    },
}

/// A batch contains only file operations, never another batch or a runner step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum FileChange {
    Edit {
        #[serde(default)]
        path: Option<String>,
        before: String,
        after: String,
    },
    CreateFile {
        path: String,
        content: String,
    },
    DeleteFile {
        path: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolOutcome {
    pub op: String,
    pub ok: bool,
    pub code: String,
    pub detail: String,
    pub commit: Option<String>,
    pub check_passed: Option<bool>,
    pub check_last_line: Option<String>,
    pub hand_in_attempt: Option<u32>,
}

pub trait CallerPort {
    fn call_verb(&mut self, verb: Name, place: Place, args: Vec<u8>) -> Result<Vec<u8>, Refusal>;
    fn now(&self) -> Moment;

    /// Whether `call_verb` takes a verb's own bytes and answers with its own. Where not, each call is a program of
    /// code mode with that one import.
    fn is_direct(&self) -> bool {
        false
    }

    /// The next run already ended and this port will replay its answer, not start it again.
    fn replaying_run(&self) -> bool {
        false
    }

    /// Runs `request` to its end where the port can, once `ready` says that it may start. `None`: it cannot, and the
    /// run is one of the vault's, started and then followed.
    fn run_now(
        &mut self,
        _request: &RunArgs,
        _ready: &dyn Fn() -> Result<(), Refusal>,
    ) -> Option<Result<RunSeen, Refusal>> {
        None
    }
}

#[derive(Debug)]
pub struct NativeToolRunner {
    assignment: Assignment,
    work: Work,
}

// How far the work is: all that its rules judge the next act by, and nothing of the assignment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Work {
    claim: Option<Claim>,
    // The program.hand_in calls this runner has made, the latest included.
    hand_ins: u32,
    // The last words of the turn, once its end was accepted: nothing is done after them.
    ended: Option<String>,
}

// The try this runner's own take opened, and its holder as tasks.get read it back.
// Replacing the claim discards the edit and its evidence together, even when
// the same person takes the same task again at the same Git head.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Claim {
    attempt: Id,
    holder: Id,
    edit: Option<Edit>,
    handed: Option<ToolOutcome>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Edit {
    head: String,
    // A check of it was started, and nobody saw its end yet.
    checking: bool,
    passing: Option<RunSeen>,
}

fn problem(why: impl Into<String>) -> Refusal {
    Refusal::new(Name::new("native_tools.refused"), why)
}

fn invalid_action(why: impl ToString) -> Refusal {
    Refusal::new(Name::new("native_tools.invalid_action"), why.to_string())
}

fn not_holder() -> Refusal {
    Refusal::new(
        pack_program::words::NOT_THE_HOLDER,
        "No matching open try for this builder",
    )
}

impl ToolOutcome {
    fn success(op: &str) -> Self {
        Self {
            op: op.into(),
            ok: true,
            code: "ok".into(),
            detail: String::new(),
            commit: None,
            check_passed: None,
            check_last_line: None,
            hand_in_attempt: None,
        }
    }
}

impl Claim {
    // The edited head, only while a check of exactly that head passed.
    fn checked_head(&self) -> Result<&str, Refusal> {
        let edit = self
            .edit
            .as_ref()
            .ok_or_else(|| problem("No committed edit"))?;
        let passing = edit
            .passing
            .as_ref()
            .ok_or_else(|| problem("No passing check"))?;
        if passing.commit.as_deref() != Some(edit.head.as_str()) {
            return Err(problem("The passing check is of another head"));
        }
        Ok(&edit.head)
    }

    // What a turn may end on: the check that passed, and the hand-in of the very commit it passed on.
    fn closes(&self) -> Result<(ToolOutcome, ToolOutcome), Refusal> {
        let head = self.checked_head()?;
        let handed = self
            .handed
            .as_ref()
            .filter(|handed| handed.commit.as_deref() == Some(head))
            .ok_or_else(|| problem("No hand-in of the checked commit"))?;
        let edit = self.edit.as_ref();
        let checked = edit.and_then(|edit| Some(checked(&edit.head, edit.passing.as_ref()?)));
        Ok((checked.expect("its head was checked"), handed.clone()))
    }

    fn handed_in(&self, row: &LandingSeen, args: &HandInArgs) -> bool {
        row.work == args.work
            && row.repo == args.repo
            && row.branch == args.branch
            && row.head == args.head
            && row.state == LandState::HandedIn
            && row.reads == "handed-in"
            && row.handed_in_by == self.holder
            && row.attempt == Some(self.attempt)
    }
}

impl Edit {
    // The host reads the tree as a check starts: nothing changes under one that runs.
    fn unwatched(&self) -> Result<(), Refusal> {
        if self.checking {
            return Err(problem(
                "The check of the edit still runs: its result comes with the next ask",
            ));
        }
        Ok(())
    }
}

// What the assigned check of `head` came to.
fn checked(head: &str, seen: &RunSeen) -> ToolOutcome {
    let passed = runs::passed(seen);
    ToolOutcome {
        ok: passed,
        code: if passed { "ok" } else { "check_failed" }.into(),
        detail: if seen.passed && !passed {
            "Final stdout line did not match the assignment exactly".into()
        } else {
            seen.reads.clone()
        },
        commit: Some(head.into()),
        check_passed: Some(passed),
        check_last_line: runs::last_line(seen).map(str::to_owned),
        ..ToolOutcome::success("check")
    }
}

impl NativeToolRunner {
    pub fn new(assignment: Assignment) -> Result<Self, Refusal> {
        // Plain work keys bypass program's task-holder check and carry no attempt.
        if !assignment
            .work_key
            .eq_ignore_ascii_case(&assignment.task.to_hex())
        {
            return Err(problem("Work key must name the assigned task"));
        }
        if assignment.done_command.trim().is_empty()
            || assignment.done_expect.trim().is_empty()
            || assignment.done_expect.contains(['\r', '\n'])
            || assignment.deadline_ms == 0
        {
            return Err(problem(
                "Expected a done command, one final line and a positive deadline",
            ));
        }
        Ok(Self {
            assignment,
            work: Work::default(),
        })
    }

    /// The try the work goes on under.
    pub fn attempt(&self) -> Option<Id> {
        self.work.claim.as_ref().map(|claim| claim.attempt)
    }

    /// The last words of the turn, once its end was accepted, with the check and the hand-in it ends on.
    pub fn ended(&self) -> Option<(&str, ToolOutcome, ToolOutcome)> {
        let (checked, handed) = self.work.claim.as_ref()?.closes().ok()?;
        Some((self.work.ended.as_deref()?, checked, handed))
    }

    pub fn parse_action(raw_json: &str) -> Result<ToolAction, Refusal> {
        // Deserialize directly so duplicate fields are not coalesced into a map. Serde's
        // internally tagged unit variants otherwise discard the rest of the object, and its
        // tagged form also reads an array led by the tag: only an object is an action.
        let action = serde_json::from_str(raw_json).map_err(invalid_action)?;
        let fields: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(raw_json).map_err(invalid_action)?;
        if matches!(action, ToolAction::Claim | ToolAction::Check) && fields.len() != 1 {
            return Err(invalid_action("Only op is allowed for this action"));
        }
        Ok(action)
    }

    pub fn run_json(
        &mut self,
        port: &mut dyn CallerPort,
        raw_json: &str,
    ) -> Result<ToolOutcome, Refusal> {
        self.step(port, Self::parse_action(raw_json)?)
    }

    pub fn run_scripted_guard_check(
        &self,
        port: &mut dyn CallerPort,
        place: Place,
        ts_code: &str,
        import_verb: Name,
    ) -> Result<RunAnswer, Refusal> {
        bridge::execute(port, place, ts_code.into(), import_verb, b"null".to_vec())
    }

    pub fn step(
        &mut self,
        port: &mut dyn CallerPort,
        action: ToolAction,
    ) -> Result<ToolOutcome, Refusal> {
        match action {
            ToolAction::Claim => self.claim(port),
            ToolAction::Plan { text } => {
                let (a, _) = self.current(port)?;
                a.note(port, "plan", text)?;
                Ok(ToolOutcome::success("plan"))
            }
            ToolAction::Edit {
                path,
                before,
                after,
            } => self.commit(
                port,
                "edit",
                vec![FileChange::Edit {
                    path,
                    before,
                    after,
                }],
            ),
            ToolAction::CreateFile { path, content } => self.commit(
                port,
                "create_file",
                vec![FileChange::CreateFile { path, content }],
            ),
            ToolAction::DeleteFile { path } => {
                self.commit(port, "delete_file", vec![FileChange::DeleteFile { path }])
            }
            ToolAction::EditBatch { changes } => self.commit(port, "edit_batch", changes),
            ToolAction::Check => self.check(port),
            ToolAction::HandIn { text } => self.hand_in(port, text),
        }
    }

    fn claim(&mut self, port: &mut dyn CallerPort) -> Result<ToolOutcome, Refusal> {
        let a = &self.assignment;
        let taken: Moved = call(port, a.table_place, tasks::TAKE, &TaskRef { task: a.task })?;
        // The take opened a new try: whatever this runner held before is over.
        self.work.claim = None;
        let attempt = taken
            .attempt
            .filter(|_| taken.task == a.task && taken.state == TaskState::Taken)
            .ok_or_else(not_holder)?;
        // take opens its try for its proved caller alone. Its id, not just the task
        // state or an assignee, must survive the readback: that try's holder is the caller.
        let holder = a.holder(port, attempt)?;
        self.work.claim = Some(Claim {
            attempt,
            holder,
            edit: None,
            handed: None,
        });
        Ok(ToolOutcome::success("claim"))
    }

    // Neither notes.create nor program.run reads the claim, so read it before either.
    fn current(&mut self, port: &mut dyn CallerPort) -> Result<(&Assignment, &mut Claim), Refusal> {
        let claim = self.work.claim.as_mut().ok_or_else(not_holder)?;
        if self.assignment.holder(port, claim.attempt)? != claim.holder {
            return Err(not_holder());
        }
        Ok((&self.assignment, claim))
    }

    // Every change mends the same commit until a check passes. Never change a head under a running check.
    fn commit(
        &mut self,
        port: &mut dyn CallerPort,
        op: &str,
        changes: Vec<FileChange>,
    ) -> Result<ToolOutcome, Refusal> {
        let (a, claim) = self.current(port)?;
        let from = match &claim.edit {
            None => &a.base_commit,
            Some(edit) => {
                edit.unwatched()?;
                if edit.passing.is_some() {
                    return Err(problem(
                        "The edit is checked: nothing is changed after that",
                    ));
                }
                &edit.head
            }
        };
        let request = a.change_request(from, changes, port.replaying_run())?;
        let seen = a.run(port, claim.holder, from, request)?;
        if !runs::passed(&seen) {
            return Err(problem(format!("Edit failed: {}", seen.reads)));
        }
        let head = a.edited_head()?;
        claim.edit = Some(Edit {
            head: head.clone(),
            checking: false,
            passing: None,
        });
        Ok(ToolOutcome {
            commit: Some(head),
            ..ToolOutcome::success(op)
        })
    }

    fn check(&mut self, port: &mut dyn CallerPort) -> Result<ToolOutcome, Refusal> {
        self.start_check(port)?;
        self.follow_check(port)
            .ok_or_else(|| problem("The assigned run did not start"))?
    }

    // Starts the assigned check of the edited head and does not wait for it. Its commit.
    fn start_check(&mut self, port: &mut dyn CallerPort) -> Result<String, Refusal> {
        let (a, claim) = self.current(port)?;
        let edit = claim
            .edit
            .as_mut()
            .ok_or_else(|| problem("No committed edit to check"))?;
        edit.unwatched()?;
        edit.passing = None;
        let request = a.check_request(&edit.head)?;
        a.start(port, &edit.head, &request)?;
        edit.checking = true;
        Ok(edit.head.clone())
    }

    /// Follows a check that was started, and that nobody followed yet, to its end. `None`: there is none.
    pub fn follow_check(
        &mut self,
        port: &mut dyn CallerPort,
    ) -> Option<Result<ToolOutcome, Refusal>> {
        let a = &self.assignment;
        let Claim { holder, edit, .. } = self.work.claim.as_mut()?;
        let edit = edit.as_mut().filter(|edit| edit.checking)?;
        edit.checking = false;
        let seen = a
            .check_request(&edit.head)
            .and_then(|request| a.follow(port, *holder, &edit.head, &request))
            .and_then(|seen| a.clean(&edit.head).map(|()| seen));
        Some(seen.map(|seen| {
            let result = checked(&edit.head, &seen);
            if result.ok {
                edit.passing = Some(seen);
            }
            result
        }))
    }

    // Accepts `text` as the last words of the turn, where a passed check and the hand-in of its commit stand.
    fn end(&mut self, port: &mut dyn CallerPort, text: String) -> Result<(), Refusal> {
        let (_, claim) = self.current(port)?;
        claim.closes()?;
        if text.trim().is_empty() {
            return Err(problem("Expected the last words of the turn"));
        }
        self.work.ended = Some(text);
        Ok(())
    }

    fn hand_in(&mut self, port: &mut dyn CallerPort, text: String) -> Result<ToolOutcome, Refusal> {
        // program.hand_in reads the claim itself (program.not_the_holder), and the landing
        // read must name the bound try: no separate claim read stands before the hand-in.
        let a = &self.assignment;
        let claim = self.work.claim.as_mut().ok_or_else(not_holder)?;
        let head = claim.checked_head()?;
        a.clean(head)?;
        let args = HandInArgs {
            work: a.work_key.clone(),
            repo: a.repo()?.into(),
            branch: a.branch.clone(),
            head: head.into(),
            route: Some(a.route.clone()),
        };
        self.work.hand_ins += 1;
        let sent: LandingSeen = call(port, a.table_place, program::HAND_IN, &args)?;
        let seen: LandingSeen = call(port, a.table_place, program::LANDING, &args.work)?;
        // The read also supplies the machine stamp; compare the hand-in fields, not that stamp.
        if ![sent, seen].iter().all(|row| claim.handed_in(row, &args)) {
            return Err(problem(
                "Hand-in does not match the checked head and bound try",
            ));
        }
        a.note(port, "result", text)?;
        let outcome = ToolOutcome {
            commit: Some(args.head),
            hand_in_attempt: Some(self.work.hand_ins),
            ..ToolOutcome::success("hand_in")
        };
        claim.handed = Some(outcome.clone());
        Ok(outcome)
    }
}

impl Assignment {
    fn holder(&self, port: &mut dyn CallerPort, attempt: Id) -> Result<Id, Refusal> {
        let seen: TaskSeen = call(
            port,
            self.table_place,
            tasks::GET,
            &TaskRef { task: self.task },
        )?;
        if seen.task != self.task || seen.state != TaskState::Taken || seen.attempt != Some(attempt)
        {
            return Err(not_holder());
        }
        seen.holder.ok_or_else(not_holder)
    }

    fn note(&self, port: &mut dyn CallerPort, kind: &str, text: String) -> Result<(), Refusal> {
        let args = notes::CreateArgs {
            kind: kind.into(),
            title: kind.into(),
            text,
            tags: vec![],
            about: vec![self.task],
            overrides: Default::default(),
            source: Source::Generated,
            written_from: vec![],
            origin: None,
        };
        let _: notes::Created = call(port, self.work_place, pack_notes::verbs::CREATE, &args)?;
        Ok(())
    }
}
