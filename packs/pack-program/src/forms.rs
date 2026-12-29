//! The forms of the pack's verbs and rows (postcard inside the core's frame; JSON at the door).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
// `tasks`' forms, from the crate `forms-tasks` that pack publishes them in. The cut over the hand-ins has the form of
// `tasks`' own cut.
pub use forms_tasks::{ExpectedState, TableCut as HandInCut, TaskRef};
use serde::{Deserialize, Serialize};

pub mod names {
    use core_pack_api::base::register::Name;
    pub const RUN_ARGS: Name = Name::new("program.form.run_args");
    pub const STARTED: Name = Name::new("program.form.started");
    pub const WORK: Name = Name::new("program.form.work");
    pub const READ_ARGS: Name = Name::new("program.form.read_args");
    pub const JOB: Name = Name::new("program.form.job");
    pub const RUN_SEEN: Name = Name::new("program.form.run_seen");
    pub const OUTCOME: Name = Name::new("program.form.outcome");
    pub const NOTHING: Name = Name::new("program.form.nothing");
    pub const REQUEST: Name = Name::new("program.form.request");
    pub const ANSWER: Name = Name::new("program.form.answer");
    pub const HAND_IN_ARGS: Name = Name::new("program.form.hand_in_args");
    pub const HAND_IN_SEEN: Name = Name::new("program.form.hand_in_seen");
    pub const HAND_IN_CUT_ARGS: Name = Name::new("program.form.hand_in_cut_args");
    pub const HAND_IN_CUT_SEEN: Name = Name::new("program.form.hand_in_cut_seen");
    pub const LAND_ARGS: Name = Name::new("program.form.land_args");
    pub const LANDING_SEEN: Name = Name::new("program.form.landing_seen");
    pub const RUNS_SEEN: Name = Name::new("program.form.runs_seen");
    pub const RESTORE_LANDING_ARGS: Name = Name::new("program.form.restore_landing_args");
    pub const READING_ARGS: Name = Name::new("program.form.reading_args");
    pub const READING_SEEN: Name = Name::new("program.form.reading_seen");
    pub const REVIEW_ARGS: Name = Name::new("program.form.review_args");
    pub const REVIEW_RECEIPT: Name = Name::new("program.form.review_receipt");
    pub const REVIEW_READ: Name = Name::new("program.form.review_read");
    pub const REVIEW_SEEN: Name = Name::new("program.form.review_seen");
}

/// `program.run`: the caller's plain work id, the worktree (a folder on the machine whose door is asked), the command
/// (one line for `sh -c`), the expected output, and the environment pairs passed through to the program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunArgs {
    pub work: String,
    pub worktree: String,
    pub command: String,
    pub expect: String,
    pub env: Vec<(String, String)>,
}

/// `program.run` as a caller asks it: a run's arguments and, last, `job` when it is to be a KEPT JOB (the module
/// [`crate::job`]). Without `job` its bytes are [`RunArgs`]'.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAsked {
    pub work: String,
    pub worktree: String,
    pub command: String,
    pub expect: String,
    pub env: Vec<(String, String)>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tail"
    )]
    pub job: Option<JobAsked>,
}

impl RunAsked {
    pub(crate) fn split(self) -> (RunArgs, Option<JobAsked>) {
        let run = RunArgs {
            work: self.work,
            worktree: self.worktree,
            command: self.command,
            expect: self.expect,
            env: self.env,
        };
        (run, self.job)
    }
}

/// A run asked as a kept job: its end wakes who started it, and its output is read while it runs. `inputs` makes it a
/// step of the build cache: the files and folders of the worktree the command reads, as paths in it. None named: it
/// is no step, and is neither looked up nor stored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobAsked {
    #[serde(default)]
    pub inputs: Vec<String>,
}

/// What stands last in a form that stood before without it: whoever knows the form of before sends nothing there.
fn tail<'de, T, D>(from: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    if from.is_human_readable() {
        return T::deserialize(from);
    }
    struct Tail<T>(std::marker::PhantomData<T>);
    impl<'de, T: Default + Deserialize<'de>> serde::de::Visitor<'de> for Tail<T> {
        type Value = T;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a last field, or nothing")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<T, A::Error> {
            if seq.size_hint().is_none() {
                return Ok(T::default());
            }
            seq.next_element()?
                .ok_or_else(|| serde::de::Error::custom("the last field is missing"))
        }
    }
    from.deserialize_tuple(1, Tail(std::marker::PhantomData))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Running,
    Ended,
    Cut,
    /// `program.stop` ended it: its group of processes was ended before the program ended by itself.
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub work: String,
    pub state: State,
}

/// What `program.run` answers: [`Started`] and, last, what a kept job's start adds to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartSeen {
    pub work: String,
    /// `Running`; `Ended` when it was served: nothing runs then.
    pub state: State,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tail"
    )]
    pub job: Option<JobStarted>,
}

impl Started {
    pub(crate) fn with(self, job: Option<JobStarted>) -> StartSeen {
        StartSeen {
            work: self.work,
            state: self.state,
            job,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobStarted {
    /// The job's name: the receipt of its run. None when it was served.
    pub job: Option<String>,
    /// The room its end wakes the starter in: the starter's at the act's place. None: there is no such room, and
    /// its end wakes nobody.
    pub wakes_in: Option<Id>,
    /// The step is unchanged: this is its kept result, and no process was started.
    pub served: Option<ServedRun>,
}

/// The result of a step as the build cache keeps it: the run that made it, its exit code and its last lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedRun {
    pub run: Id,
    pub exit: i32,
    pub last_lines: Vec<String>,
}

/// `program.read`: a work id, alone as before or with a stretch of the output of its newest run. At the door a text,
/// or `{"work", "output": {"from", "len"}}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRead {
    pub work: String,
    pub output: Option<Stretch>,
}

/// Bytes of an output: where they begin, and how many at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stretch {
    pub from: u64,
    pub len: u64,
}

#[derive(Serialize, Deserialize)]
struct RunReadParts {
    work: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tail"
    )]
    output: Option<Stretch>,
}

impl Serialize for RunRead {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self.output {
            None => self.work.serialize(to),
            output => RunReadParts {
                work: self.work.clone(),
                output,
            }
            .serialize(to),
        }
    }
}

impl<'de> Deserialize<'de> for RunRead {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Text {
            Work(String),
            Parts(RunReadParts),
        }
        let parts = if from.is_human_readable() {
            match Text::deserialize(from)? {
                Text::Work(work) => RunReadParts { work, output: None },
                Text::Parts(parts) => parts,
            }
        } else {
            RunReadParts::deserialize(from)?
        };
        Ok(RunRead {
            work: parts.work,
            output: parts.output,
        })
    }
}

/// The kept run: the row under its work id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRow {
    pub asked: RunArgs,
    /// Who asked: the proved caller of `program.run`.
    pub who: Id,
    /// The machine the run was asked and started on: read from the stamp of the asking row when its outcome is kept.
    pub machine: Option<Id>,
    pub state: State,
    /// The exit code; none for a program a signal ended, or one that could not be started.
    pub exit: Option<i32>,
    pub millis: u64,
    /// The last lines of the standard output and of the standard error.
    pub last_lines: Vec<String>,
    pub last_error_lines: Vec<String>,
    /// Why it did not run, when the host could not start it.
    pub not_started: Option<String>,
}

/// The tree a run started on, as the host read it before it started the program: the commit checked out in the
/// worktree, and whether the tracked files differed from that commit (a run of a changed tree is no run of the commit).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tree {
    pub commit: String,
    pub changed: bool,
}

/// One run's receipt, kept under its work id and its number there: each `program.run` is its own, named by the act
/// it was asked under. The run's row is as a run was kept before receipts; the tree is the host's (none: the
/// worktree is no git tree, or the host did not read it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptRow {
    pub receipt: String,
    pub number: u32,
    pub run: RunRow,
    pub tree: Option<Tree>,
    /// The fence the run went behind, as the host named it (row program-run-fenced); none: a run outside the fence (the
    /// Owner's own, or a receipt kept before runs were fenced: [`ReceiptBefore`]). A landing of a seat takes only a
    /// receipt that names one.
    pub fence: Option<String>,
    /// The set the Owner admitted beyond the fence for the run (row fence-carries-real-done-command: the Setting
    /// `program.run.admit` at the act's place, as the host's runner named it); none: nothing beyond the fence.
    pub admitted: Option<String>,
    /// What is kept of it as a job; none: it was not asked as one, and nobody stopped it.
    pub job: Option<JobRow>,
    /// Only a named fence proved by the host counts. Older receipts carry no proof.
    #[serde(default, deserialize_with = "tail")]
    pub fence_proved: bool,
}

impl ReceiptRow {
    /// Whether `program.stop` was asked for it.
    pub fn stop_asked(&self) -> bool {
        self.job
            .as_ref()
            .is_some_and(|job| job.stopped_by.is_some())
    }
}

/// What a receipt keeps of a kept job, and of any run that was asked to stop.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobRow {
    pub wakes_in: Option<Id>,
    pub step: Option<StepRow>,
    /// Who asked `program.stop` for it.
    pub stopped_by: Option<Id>,
    /// What its end could not do (the wake, the store), one line each with the refusal's word.
    pub undone: Vec<String>,
}

/// The step a job was started as: what beside its command and its environment decides its result, and its inputs as
/// the host read them before the start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRow {
    pub platform: Vec<(String, String)>,
    pub inputs: Vec<InputRow>,
}

/// An input: its path in the worktree, and the SHA-256 and the length of what the host wrote down of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputRow {
    pub path: String,
    pub sha256: [u8; 32],
    pub bytes: u64,
}

/// A receipt as it was kept before kept jobs: it reads on, as no job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptAdmitted {
    pub receipt: String,
    pub number: u32,
    pub run: RunRow,
    pub tree: Option<Tree>,
    pub fence: Option<String>,
    pub admitted: Option<String>,
}

impl From<ReceiptAdmitted> for ReceiptRow {
    fn from(b: ReceiptAdmitted) -> ReceiptRow {
        ReceiptRow {
            receipt: b.receipt,
            number: b.number,
            run: b.run,
            tree: b.tree,
            fence: b.fence,
            admitted: b.admitted,
            job: None,
            fence_proved: false,
        }
    }
}

/// A receipt as it was kept before the Owner's admitted set: it reads on, with none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptFenced {
    pub receipt: String,
    pub number: u32,
    pub run: RunRow,
    pub tree: Option<Tree>,
    pub fence: Option<String>,
}

impl From<ReceiptFenced> for ReceiptRow {
    fn from(b: ReceiptFenced) -> ReceiptRow {
        ReceiptRow {
            receipt: b.receipt,
            number: b.number,
            run: b.run,
            tree: b.tree,
            fence: b.fence,
            admitted: None,
            job: None,
            fence_proved: false,
        }
    }
}

/// A receipt as it was kept before runs were fenced: it reads on, with no fence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptBefore {
    pub receipt: String,
    pub number: u32,
    pub run: RunRow,
    pub tree: Option<Tree>,
}

impl From<ReceiptBefore> for ReceiptRow {
    fn from(b: ReceiptBefore) -> ReceiptRow {
        ReceiptRow {
            receipt: b.receipt,
            number: b.number,
            run: b.run,
            tree: b.tree,
            fence: None,
            admitted: None,
            job: None,
            fence_proved: false,
        }
    }
}

/// The first line that differs: its number among the expected lines (1 first), what was expected, what was printed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Differs {
    pub line: u32,
    pub expected: String,
    pub printed: String,
}

/// What `program.read` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSeen {
    pub work: String,
    pub who: Id,
    pub machine: Option<Id>,
    pub worktree: String,
    pub command: String,
    pub expect: String,
    pub state: State,
    pub exit: Option<i32>,
    pub seconds: u64,
    pub millis: u64,
    pub last_lines: Vec<String>,
    pub last_error_lines: Vec<String>,
    /// `done command passed` (exit 0 WITH the expected lines printed last), `did not print what it should` (exit 0),
    /// `exited <code>`, `ended by a signal`, `not started`, `cut`, `stopped`, `stopping` (a stop was asked and its
    /// end is not told yet) or `running`.
    pub reads: String,
    pub differs: Option<Differs>,
    pub not_started: Option<String>,
    /// The receipt of this run (the act it was asked under) and its number under the work id, 1 first; none for a
    /// run kept before receipts.
    pub receipt: Option<String>,
    pub number: u32,
    /// The commit the worktree stood at when the program started, and whether its tracked files differed from it.
    pub commit: Option<String>,
    pub changed: bool,
    /// The expected lines were the last lines printed; and it passed: ended with exit 0 and printed them.
    pub printed: bool,
    pub passed: bool,
    /// The fence the run went behind (`host.fence.linux_landlock_run`); none: it ran outside the fence (row
    /// program-run-fenced).
    pub fence: Option<String>,
    /// What the Owner admitted beyond the fence for it, as words (`read:<folder>`, `write:<folder>`,
    /// `sockets:local`); none: nothing (row fence-carries-real-done-command).
    pub admitted: Option<String>,
    /// The last line it printed (its output's, else its error output's); none while it runs.
    pub last: Option<String>,
    /// What there is to say of it as a job; none: it was not asked as one, and nobody stopped it.
    pub job: Option<JobSeen>,
}

/// A kept job beside its run: its name is the run's `receipt`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobSeen {
    /// The room its end wakes the starter in; none: it wakes nobody.
    pub wakes_in: Option<Id>,
    /// The inputs it was named with, as a step of the build cache.
    pub inputs: Vec<String>,
    pub stopped_by: Option<Id>,
    /// What its end could not do (the wake, the store), one line each with the refusal's word.
    pub undone: Vec<String>,
    /// The stretch of the output that was asked for, while it runs; none: none was asked, or it runs no more.
    pub output: Option<OutputSeen>,
}

/// A stretch of a running job's output, as it stands on the machine that runs it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputSeen {
    pub from: u64,
    /// Where the next stretch begins.
    pub next: u64,
    /// How many bytes it has printed so far.
    pub total: u64,
    pub text: String,
}

/// The request to the host's process port (the body of the request frame, as JSON).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessRequest {
    pub worktree: String,
    pub command: String,
    pub env: Vec<(String, String)>,
    /// How many last lines of each output the host keeps.
    pub keep: u32,
    /// Read the worktree's commit, and whether its tracked files differ from it, before the program starts.
    #[serde(default)]
    pub tree: bool,
    /// The Owner's own program, asked by his own hand: the host runs it as its user. Any other (a seat's) runs
    /// confined: it reaches neither the vault's data and key folders nor the host's processes and units.
    #[serde(default)]
    pub owners: bool,
    /// Run behind the fence (row program-run-fenced): a seat's `program.run` goes through the host's sandbox runner,
    /// behind `host.fence.linux_landlock_run`. Not said: as before (a seat's landing program, confined by bubblewrap,
    /// runs its done command through that runner itself).
    #[serde(default)]
    pub fenced: bool,
    /// What the Owner admitted beyond the fence (row fence-carries-real-done-command): the Setting `program.run.admit`
    /// at the act's place, for a seat's run; empty: nothing (and always for the Owner's own, which is not fenced).
    #[serde(default)]
    pub admit: String,
    /// Who asked the run: the act's proved actor, as hex (row carriage-carries-own-key-only). The host carries into
    /// a seat's fenced run a key folder its env names only when that folder's key speaks for this person; none or
    /// empty: no key folder is carried.
    #[serde(default)]
    pub actor: String,
}

/// The request of a run, and `live` when it is a kept job's: the host then keeps its output at hand while it runs.
#[derive(Serialize)]
pub(crate) struct LiveRequest<'a> {
    #[serde(flatten)]
    pub run: &'a ProcessRequest,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
}

/// The host's answer (the body of the far answer, as JSON).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessAnswer {
    pub exit: Option<i32>,
    pub millis: u64,
    pub out: Vec<String>,
    pub err: Vec<String>,
    /// The tree the program started on, when it was asked for and the worktree is a git tree.
    #[serde(default)]
    pub tree: Option<Tree>,
    /// The fence the program ran behind (`host.fence.linux_landlock_run`); none: the Owner's own, as the host's user.
    #[serde(default)]
    pub fence: Option<String>,
    /// The fence's refusal by name when nothing ran (the fence is not proved on that machine): never run bare.
    #[serde(default)]
    pub refused: Option<String>,
    /// The set the runner widened the fence by, as words; empty or none: nothing.
    #[serde(default)]
    pub admitted: Option<String>,
    /// Whether the host proved the fence held for this run.
    #[serde(default)]
    pub fence_proved: bool,
}

/// `program.hand_in`: the row's plain work id, the folder of the repository on the machine whose door is asked, the
/// branch and the head commit the builder hands in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandInArgs {
    pub work: String,
    pub repo: String,
    pub branch: String,
    pub head: String,
    /// The route of the builder who hands in (M3 piece 7): the role in `model.roles` its model is bound to. A second
    /// reading of this row goes to another route. None: not said (no route is then the builder's).
    #[serde(default)]
    pub route: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HandInRequest {
    work: String,
    repo: String,
    branch: String,
    head: String,
    route: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected: Option<ExpectedState>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Previous {
    pub tasks: HandInCut,
    pub program: HandInCut,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct AcceptedDelta {
    pub previous: Previous,
    pub revision: u64,
    pub seq: u64,
}

/// The optional peer projection gives the ordinal of this particular
/// acceptance, which need not be the latest event at the place.
#[derive(Serialize, Deserialize)]
struct CutQuery {
    work: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    with_seq: bool,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Standing {
    pub seq: Option<u64>,
}

/// Walk a reply with an optional positional extension. The legacy reply
/// is unchanged, including its named fields at top level. Only for outputs:
/// absence of an extension can never opt a write out of comparison.
struct Extended<R, D> {
    reply: R,
    delta: Option<D>,
}

#[derive(Serialize, Deserialize)]
struct NamedReply<R, D> {
    #[serde(flatten)]
    reply: R,
    #[serde(skip_serializing_if = "Option::is_none")]
    delta: Option<D>,
}

impl<R: Serialize, D: Serialize> Serialize for Extended<R, D> {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            NamedReply {
                reply: &self.reply,
                delta: self.delta.as_ref(),
            }
            .serialize(to)
        } else {
            match &self.delta {
                Some(delta) => (&self.reply, delta).serialize(to),
                None => self.reply.serialize(to),
            }
        }
    }
}

impl<'de, R: Deserialize<'de>, D: Deserialize<'de>> Deserialize<'de> for Extended<R, D> {
    fn deserialize<T: serde::Deserializer<'de>>(from: T) -> Result<Self, T::Error> {
        if from.is_human_readable() {
            let NamedReply { reply, delta } = NamedReply::deserialize(from)?;
            return Ok(Self { reply, delta });
        }
        #[derive(Deserialize)]
        struct Positional<R, D> {
            reply: R,
            #[serde(
                deserialize_with = "extension",
                bound(deserialize = "D: Deserialize<'de>")
            )]
            delta: Option<D>,
        }
        fn extension<'de, D: Deserialize<'de>, T: serde::Deserializer<'de>>(
            from: T,
        ) -> Result<Option<D>, T::Error> {
            Ok(D::deserialize(from).ok())
        }
        let Positional { reply, delta } = Positional::deserialize(from)?;
        Ok(Self { reply, delta })
    }
}

/// `program.second_reading` (M3 piece 7): a second reading of a handed-in row, asked by its work id with its branch
/// and its piece. The route it is dispatched on: this one, else the Setting `program.reading.route`; never the route
/// the builder handed in with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingArgs {
    pub work: String,
    pub branch: String,
    pub piece: String,
    #[serde(default)]
    pub route: Option<String>,
}

/// One reading that came back: who asked, what was read, the route it went on, the reader (the model that served it,
/// and its offer), the verdict line, and how many findings it left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    /// The act it was asked under (hex): its finding rows name it.
    pub act: String,
    pub asked_by: Id,
    pub branch: String,
    pub piece: String,
    pub head: String,
    pub route: String,
    pub reader: String,
    pub offer: String,
    pub verdict: Option<String>,
    pub findings: u32,
}

/// The reading kept under a hand-in's work id: the builder's route (from the hand-in) and the last reading. A hand-in
/// again puts it anew, with no reading.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingRow {
    pub work: String,
    pub builder_route: Option<String>,
    pub reading: Option<Reading>,
}

/// One finding of a reading, a row of its own on the task's row (under its work id): signed as the reader's (the model
/// that served and its offer) and naming the route it came on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingRow {
    pub work: String,
    pub number: u32,
    pub text: String,
    pub reader: String,
    pub offer: String,
    pub route: String,
    pub asked_by: Id,
    /// The act of the reading it came back from (hex).
    pub reading: String,
}

/// What `program.second_reading` answers and `program.reading` reads: the hand-in's work id, the builder's route, the
/// last reading, how many findings it left, and its finding rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingSeen {
    pub work: String,
    pub builder_route: Option<String>,
    pub reading: Option<Reading>,
    pub findings: u32,
    pub rows: Vec<FindingRow>,
}

/// `program.land`:the handed-in row's work id, the target branch of the repository, the remote it is pushed to, and
/// the file of this machine's own patterns for the scan (host names, account names, private paths; empty: none).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandArgs {
    pub work: String,
    pub target: String,
    pub remote: String,
    pub private: String,
}

/// `program.restore_landing` (TEAM2-05): the row's work id in the restored table, and the branch and the landed commit
/// its copy carried.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreLandingArgs {
    pub work: String,
    pub branch: String,
    pub commit: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandState {
    HandedIn,
    Landing,
    Landed,
    /// The scan hit: nothing was pushed.
    Stopped,
    /// The branch could not merge (or moved, or adds nothing): back to its builder, no failed approach.
    HandedBack,
    Failed,
    Cut,
}

/// The landing kept under the row's work id, and what `program.landing` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandingSeen {
    pub work: String,
    pub repo: String,
    pub branch: String,
    pub head: String,
    pub handed_in_by: Id,
    pub state: LandState,
    /// `handed-in`, `landing`, `landed`, `stopped by the scan`, `handed back`, `failed` or `cut`.
    pub reads: String,
    pub target: Option<String>,
    pub remote: Option<String>,
    pub landed_by: Option<Id>,
    pub machine: Option<Id>,
    /// The commit on the target branch and on the remote.
    pub commit: Option<String>,
    /// The scan's line: what ran, before the push, and its hits.
    pub scan: Option<String>,
    /// What the scan hit (a file and what was found in it, never the text), or the files of the conflict.
    pub hits: Vec<String>,
    pub files: Vec<String>,
    pub why: Option<String>,
    /// The receipt the landing took: a passed run (exit 0 with the expected output) of exactly the handed-in head,
    /// under the row's work id. None before a landing, and on a landing kept before receipts.
    pub receipt: Option<String>,
    /// After the publish: the last line of the after command the Owner set (`after: <line>`), or `after: not set`.
    pub after: Option<String>,
    /// Then: the last line of the grade command the Owner set (`grade: <line>`), or `grade: not set`.
    pub grade: Option<String>,
    /// THE TRY IT CARRIES (TEAM3-02): the open try of the task the work id names, held by the one who handed it in, as
    /// the hand-in read it; the landing closes that try and no other. None: plain work, the Owner's own hand-in, or a
    /// landing kept before tries.
    pub attempt: Option<Id>,
}

/// The task hand-in accepted by one act, never written again: `id` and `at` are the act's
/// (its receipt's call and moment), `work` and `task` the task handed in, `place` its exact
/// place, `holder` the holder of the task's open try, and `attempt` that open try.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandInProof {
    pub id: Id,
    pub at: Moment,
    pub work: String,
    pub task: Id,
    pub place: Place,
    pub repo: String,
    pub branch: String,
    pub head: String,
    pub holder: Id,
    pub attempt: Id,
}

/// Positional task reply. Postcard writes the landing prefix, then the proof itself:
/// no option tag before the proof and no change at all to a plain work reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandInSeen {
    pub landing: LandingSeen,
    pub proof: HandInProof,
}

/// The door's form of `program.hand_in` (`program.form.hand_in_seen`): the landing's own fields
/// at top level in order, followed by `proof` (`HandInProof` for a task acceptance, `null` for
/// plain work). Positional bytes preserve the exact `LandingSeen` prefix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandInReply {
    pub work: String,
    pub repo: String,
    pub branch: String,
    pub head: String,
    pub handed_in_by: Id,
    pub state: LandState,
    pub reads: String,
    pub target: Option<String>,
    pub remote: Option<String>,
    pub landed_by: Option<Id>,
    pub machine: Option<Id>,
    pub commit: Option<String>,
    pub scan: Option<String>,
    pub hits: Vec<String>,
    pub files: Vec<String>,
    pub why: Option<String>,
    pub receipt: Option<String>,
    pub after: Option<String>,
    pub grade: Option<String>,
    pub attempt: Option<Id>,
    #[serde(default, with = "proof_tail")]
    pub proof: Option<HandInProof>,
}

mod proof_tail {
    use super::HandInProof;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(
        proof: &Option<HandInProof>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match proof {
            Some(proof) => proof.serialize(serializer),
            None => serializer.serialize_unit(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<HandInProof>, D::Error> {
        if deserializer.is_human_readable() {
            return Option::deserialize(deserializer);
        }
        // As with tasks' positional tails, postcard reports end of input rather than
        // using a field default when the original form ends here.
        Ok(HandInProof::deserialize(deserializer).ok())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandInCutArgs {
    #[serde(default)]
    pub work: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct HandInCutSeen {
    pub cut: HandInCut,
    /// Absent only for the stamp-only request. A task without hand-ins has an empty list.
    pub history: Option<Vec<HandInProof>>,
    pub current: Option<HandInProof>,
}

impl Serialize for HandInCutSeen {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        // Positional readers always need both option tags, even on the stamp-only path.
        let only_cut = serializer.is_human_readable() && self.history.is_none();
        let mut reply =
            serializer.serialize_struct("HandInCutSeen", if only_cut { 1 } else { 3 })?;
        reply.serialize_field("cut", &self.cut)?;
        if !only_cut {
            reply.serialize_field("history", &self.history)?;
            reply.serialize_field("current", &self.current)?;
        }
        reply.end()
    }
}

/// A landing as it was kept with the after and the grade and before the try: read in that form when the row does not
/// read as [`LandingSeen`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandingAfter {
    pub work: String,
    pub repo: String,
    pub branch: String,
    pub head: String,
    pub handed_in_by: Id,
    pub state: LandState,
    pub reads: String,
    pub target: Option<String>,
    pub remote: Option<String>,
    pub landed_by: Option<Id>,
    pub machine: Option<Id>,
    pub commit: Option<String>,
    pub scan: Option<String>,
    pub hits: Vec<String>,
    pub files: Vec<String>,
    pub why: Option<String>,
    pub receipt: Option<String>,
    pub after: Option<String>,
    pub grade: Option<String>,
}

impl From<LandingAfter> for LandingSeen {
    fn from(b: LandingAfter) -> LandingSeen {
        LandingSeen {
            work: b.work,
            repo: b.repo,
            branch: b.branch,
            head: b.head,
            handed_in_by: b.handed_in_by,
            state: b.state,
            reads: b.reads,
            target: b.target,
            remote: b.remote,
            landed_by: b.landed_by,
            machine: b.machine,
            commit: b.commit,
            scan: b.scan,
            hits: b.hits,
            files: b.files,
            why: b.why,
            receipt: b.receipt,
            after: b.after,
            grade: b.grade,
            attempt: None,
        }
    }
}

/// THE LANDING AS IT WAS SENT (TEAM3-01), kept by the act that sent it: its work id first (so a row kept before reads as
/// that work id alone), then the landing as it read when its program started. Its program's outcome is the outcome of
/// THAT hand-in: it is written on the work id's landing only while that is still the same hand-in in flight; a hand-in
/// that replaced it is left as it reads, and the outcome is kept here, under the act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandSent {
    pub work: String,
    pub landing: LandingSeen,
}

/// A landing as it was kept with receipts and before the after and the grade: read in that form when the row does not
/// read as [`LandingSeen`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandingReceipt {
    pub work: String,
    pub repo: String,
    pub branch: String,
    pub head: String,
    pub handed_in_by: Id,
    pub state: LandState,
    pub reads: String,
    pub target: Option<String>,
    pub remote: Option<String>,
    pub landed_by: Option<Id>,
    pub machine: Option<Id>,
    pub commit: Option<String>,
    pub scan: Option<String>,
    pub hits: Vec<String>,
    pub files: Vec<String>,
    pub why: Option<String>,
    pub receipt: Option<String>,
}

impl From<LandingReceipt> for LandingSeen {
    fn from(b: LandingReceipt) -> LandingSeen {
        LandingSeen {
            work: b.work,
            repo: b.repo,
            branch: b.branch,
            head: b.head,
            handed_in_by: b.handed_in_by,
            state: b.state,
            reads: b.reads,
            target: b.target,
            remote: b.remote,
            landed_by: b.landed_by,
            machine: b.machine,
            commit: b.commit,
            scan: b.scan,
            hits: b.hits,
            files: b.files,
            why: b.why,
            receipt: b.receipt,
            after: None,
            grade: None,
            attempt: None,
        }
    }
}

/// A landing as it was kept before receipts: read in that form when the row does not read as [`LandingSeen`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandingBefore {
    pub work: String,
    pub repo: String,
    pub branch: String,
    pub head: String,
    pub handed_in_by: Id,
    pub state: LandState,
    pub reads: String,
    pub target: Option<String>,
    pub remote: Option<String>,
    pub landed_by: Option<Id>,
    pub machine: Option<Id>,
    pub commit: Option<String>,
    pub scan: Option<String>,
    pub hits: Vec<String>,
    pub files: Vec<String>,
    pub why: Option<String>,
}

impl From<LandingBefore> for LandingSeen {
    fn from(b: LandingBefore) -> LandingSeen {
        LandingSeen {
            work: b.work,
            repo: b.repo,
            branch: b.branch,
            head: b.head,
            handed_in_by: b.handed_in_by,
            state: b.state,
            reads: b.reads,
            target: b.target,
            remote: b.remote,
            landed_by: b.landed_by,
            machine: b.machine,
            commit: b.commit,
            scan: b.scan,
            hits: b.hits,
            files: b.files,
            why: b.why,
            receipt: None,
            after: None,
            grade: None,
            attempt: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewPhase {
    PacketGo,
    Proof,
    Ahead,
    Hand,
    Clearance,
    Audit,
    Count,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewRule {
    pub place: core_pack_api::rows::scope::Place,
    pub phase: ReviewPhase,
    pub policy: Id,
    pub referee: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewSubject {
    pub work: String,
    pub phase: ReviewPhase,
    pub place: core_pack_api::rows::scope::Place,
    pub task: Id,
    pub attempt: Id,
    pub base: String,
    pub hand_in: String,
    pub manifest: Vec<Id>,
    pub checker: Id,
    pub policy: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewDecision {
    Approve,
    Reject,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ReviewArgs {
    Request {
        key: Id,
        subject: ReviewSubject,
    },
    File {
        key: Id,
        request: Id,
        issuer: Id,
        subject: ReviewSubject,
        decision: ReviewDecision,
        supersedes: Option<Id>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewReceipt {
    pub id: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewRead {
    pub request: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filing {
    pub id: Id,
    pub reviewer: Id,
    pub decision: ReviewDecision,
    pub supersedes: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewStatus {
    Pending,
    Cleared,
    Dissent,
    Stale,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewSeen {
    pub request: Id,
    pub issuer: Id,
    pub subject: ReviewSubject,
    pub status: ReviewStatus,
    pub history: Vec<Filing>,
    pub effective: Option<Id>,
}

pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<RunAsked>(names::RUN_ARGS);
    w.form::<StartSeen>(names::STARTED);
    w.form::<String>(names::WORK);
    w.form::<RunRead>(names::READ_ARGS);
    w.form::<String>(names::JOB);
    w.form::<RunSeen>(names::RUN_SEEN);
    w.form::<core_pack_api::OutcomeTold>(names::OUTCOME);
    w.form::<()>(names::NOTHING);
    w.bytes(names::REQUEST);
    w.bytes(names::ANSWER);
    w.form::<HandInRequest>(names::HAND_IN_ARGS);
    w.form::<Extended<HandInReply, AcceptedDelta>>(names::HAND_IN_SEEN);
    w.form::<CutQuery>(names::HAND_IN_CUT_ARGS);
    w.form::<Extended<HandInCutSeen, Standing>>(names::HAND_IN_CUT_SEEN);
    w.form::<LandArgs>(names::LAND_ARGS);
    w.form::<Extended<LandingSeen, crate::ahead::Requests>>(names::LANDING_SEEN);
    w.form::<Vec<RunSeen>>(names::RUNS_SEEN);
    w.form::<RestoreLandingArgs>(names::RESTORE_LANDING_ARGS);
    w.form::<ReadingArgs>(names::READING_ARGS);
    w.form::<ReadingSeen>(names::READING_SEEN);
    w.form::<ReviewArgs>(names::REVIEW_ARGS);
    w.form::<ReviewReceipt>(names::REVIEW_RECEIPT);
    w.form::<ReviewRead>(names::REVIEW_READ);
    w.form::<ReviewSeen>(names::REVIEW_SEEN);
    crate::files::walk(w);
    crate::builder::walk(w);
}
