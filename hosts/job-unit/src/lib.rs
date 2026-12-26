//! One job, one host-owned unit: the job dies at its own bound.
//!
//! [`JobControl`] owns a protected journal directory. [`JobControl::plan`] binds a [`Request`] to
//! its unit and its moments and changes nothing; [`JobControl::launch`] checks the request again,
//! claims its key durably, then has a [`Backend`] isolate, arm and exec, in that order, with the
//! same plan. [`JobControl::launch_when`] also asks its caller, with the unit armed and right
//! before exec, whether it may still start. [`JobControl::collect`] asks the backend's host
//! authority for the end and keeps the one durable [`End`] of a key; [`JobControl::end`] reads
//! that end and asks nobody. A step the host failed and said why of ([`Error::Failed`]) ends the
//! key as a refusal does: its words are kept, the unit is taken back and the key gets its end,
//! [`Cause::Failed`] at no length.
//!
//! The evidence protocol of every backend, the production [`Linux`] one as any controlled one:
//! - `arm(plan, recorder)` establishes, before it returns, a cutoff and a host recorder that need
//!   no caller: TERM by `plan.term`, the whole unit killed and observed empty by `plan.deadline`.
//! - `observe(plan)` answers [`Observation::Empty`] only for a whole unit the host saw empty; its
//!   `release` is the host's release evidence id, never the job's own key.
//! - A host recorder that writes `<recorder>/<unit>.release` once the whole unit is empty (the
//!   [`Linux`] one does) puts the release evidence id on its first line (66 lowercase hex
//!   characters); an observed end must then carry that id. The job has no access to the recorder
//!   directory, so it is never a source of release authority.
//!
//! README.md beside this crate says how the qualification program runs on a disposable host.

use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::{ContentHash, rows::scope::Moment};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

mod check;
mod journal;
mod linux;
pub mod tail;

pub use linux::{BaseEntry, MACHINE_BASE};

/// The evidence id of a bar: this journal's own record that the key was never let go.
const PURPOSE_BARRED: Purpose = Purpose::new("host.job_unit.barred");
/// The evidence id of a failure: this journal's own record that the host never made or started
/// the unit.
const PURPOSE_FAILED: Purpose = Purpose::new("host.job_unit.failed");

/// The most of a failed step's command line and of its standard error that [`Failed`] gives back,
/// each: the first bytes, cut back to a whole character, and then how many bytes more there were.
pub const SAID_BYTES: usize = 2048;

/// The bounds of one job: all positive, the grace strictly below the maximum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub memory_bytes: u64,
    pub tasks: u32,
    pub disk_bytes: u64,
    /// `None`: CPU only. `Some(name)`: one whole device below `/dev`, by its name (`card-1`) or
    /// its path. Whether another job has it too is the caller's to say: no bound here divides a
    /// device's memory. One of NVIDIA's cards (`nvidia0`) brings the control nodes of its driver with
    /// it, which are no card's own (README.md, "The device of a job").
    pub device: Option<String>,
    pub maximum_ms: u64,
    pub grace_ms: u64,
}

/// What a caller asks to run: a pinned entry of a trusted immutable local mirror, the pinned
/// inputs beside it, a fresh scratch of its own, the declared outputs and a separate account.
/// Entry and inputs are relative to the mirror, outputs relative to the scratch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub key: Id,
    pub mirror: PathBuf,
    pub entry: PathBuf,
    pub pin: ContentHash,
    pub args: Vec<String>,
    pub inputs: Vec<(PathBuf, ContentHash)>,
    pub scratch: PathBuf,
    pub outputs: Vec<PathBuf>,
    pub account: String,
    pub bounds: Bounds,
}

/// A request bound to its unit and its moments: `deadline = start + maximum_ms`,
/// `term = deadline - grace_ms`; no network, a file wall.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub request: Request,
    pub unit: String,
    pub start: Moment,
    pub term: Moment,
    pub deadline: Moment,
    pub network: bool,
    pub file_wall: bool,
}

/// Why a unit became empty: the job ended on its own, its cutoff fired, it was stopped, or its
/// start was barred, so it was empty from the first ([`JobControl::barred`] has the word); or the
/// host failed to make or start it, so it was empty from the first too ([`JobControl::failed`] has
/// what the host said).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Exited,
    Cutoff,
    Stopped,
    Barred,
    Failed,
}

impl Cause {
    /// The word the journal keeps this cause by, which is the unit's own word for its end.
    pub fn word(self) -> &'static str {
        match self {
            Cause::Exited => "exited",
            Cause::Cutoff => "cutoff",
            Cause::Stopped => "stopped",
            Cause::Barred => "barred",
            Cause::Failed => "failed",
        }
    }
}

/// The one end of a job: its unit empty, since when and why, and the host's release evidence id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    pub key: Id,
    pub unit: String,
    pub start: Moment,
    pub empty: Moment,
    pub cause: Cause,
    pub exit: Option<i32>,
    pub release: Id,
}

/// What a host authority says of a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Observation {
    Live,
    Unknown,
    Empty(End),
}

/// What a host said of a step of a unit that failed: the command line it ran, without the words of
/// the job's own program; its exit status; and what it wrote to its standard error. A step that is
/// no command (a file the backend writes, a check of its own) is named instead of a command line,
/// and its error stands for the standard error. The two texts are bounded by [`SAID_BYTES`] each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub command: String,
    /// `None`: it ended with no exit status of its own (it could not be started, or a signal ended
    /// it), or it was no command.
    pub status: Option<i32>,
    pub stderr: String,
}

impl Failed {
    /// What a step said, each text cut to [`SAID_BYTES`].
    pub fn new(command: &str, status: Option<i32>, stderr: &str) -> Failed {
        Failed {
            command: bounded(command),
            status,
            stderr: bounded(stderr),
        }
    }
}

/// The words a failure is told in: the command, how it ended, and what it said.
impl fmt::Display for Failed {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.status {
            Some(status) => write!(to, "`{}` exited with {status}", self.command)?,
            None => write!(to, "`{}` failed", self.command)?,
        }
        if self.stderr.is_empty() {
            Ok(())
        } else {
            write!(to, ": {}", self.stderr)
        }
    }
}

/// The first [`SAID_BYTES`] of `text`, cut back to a whole character, and how many bytes more it
/// had.
fn bounded(text: &str) -> String {
    if text.len() <= SAID_BYTES {
        return text.to_string();
    }
    let mut cut = SAID_BYTES;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{} ... ({} bytes more)", &text[..cut], text.len() - cut)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Io,
    Bounds,
    Path,
    Pin,
    Account,
    Isolation,
    Arm,
    Exists,
    Unknown,
    InvalidEnd,
    Late,
    /// The start was refused before `exec`; nothing of the unit is left and its end is recorded.
    Barred,
    /// The host failed a step of the unit and said why. From a backend: nothing of the unit runs.
    /// From [`JobControl::launch_when`]: the words are kept ([`JobControl::failed`]), nothing of
    /// the unit is left and its end is recorded.
    Failed(Failed),
}

/// A host that holds units. `isolate` enforces the limits and the walls, `arm` the cutoff and
/// the recorder, `exec` starts the entry; `observe` is the host's own view of the unit.
pub trait Backend {
    fn isolate(&self, plan: &Plan) -> Result<(), Error>;
    fn arm(&self, plan: &Plan, recorder: &Path) -> Result<(), Error>;
    fn exec(&self, plan: &Plan) -> Result<(), Error>;
    fn observe(&self, plan: &Plan) -> Result<Observation, Error>;
    /// Tells the whole unit to end; the host kills it once the plan's grace has passed.
    fn stop(&self, plan: &Plan) -> Result<(), Error>;
    /// Kills the whole unit at once, also while it is stopping. A backend that cannot says so: the caller then knows
    /// that nothing was killed, and asks again.
    fn kill(&self, _plan: &Plan) -> Result<(), Error> {
        Err(Error::Unknown)
    }
    /// Takes back a unit whose start was barred, armed or not made at all. `Ok` only when nothing
    /// of it can start later; asked again it answers the same.
    fn disarm(&self, plan: &Plan) -> Result<(), Error> {
        self.stop(plan)
    }
    /// Updates the extra host paths the machine's Owner named to stand read-only in every unit's
    /// view on this machine (`machine.unit_readable_paths`). An order's [`Request`] never carries
    /// host paths; a backend that runs no Linux unit ignores this.
    fn set_owner_readable(&self, _paths: Vec<PathBuf>) {}
}

/// The production backend: the host's own service manager (systemd) holds the unit.
/// Holds the machine Owner's extra read-only paths (`machine.unit_readable_paths`), defaulting to
/// empty (nothing more than row 1's view); an order's [`Request`] never names host paths.
#[derive(Clone, Debug, Default)]
pub struct Linux {
    owner_readable: Arc<RwLock<Vec<PathBuf>>>,
}

impl Linux {
    /// A Linux backend with no extra Owner-named readable paths (row 1's view).
    pub fn new() -> Self {
        Self::default()
    }

    /// A Linux backend initialized with the machine Owner's extra read-only paths.
    pub fn with_owner_readable(paths: Vec<PathBuf>) -> Self {
        Self {
            owner_readable: Arc::new(RwLock::new(paths)),
        }
    }

    /// Current snapshot of the Owner's extra read-only paths; empty if unreadable (poisoned).
    pub fn owner_readable(&self) -> Vec<PathBuf> {
        self.owner_readable
            .read()
            .map(|paths| paths.clone())
            .unwrap_or_default()
    }
}

/// The job control of one journal directory: construct by [`JobControl::open`], drop to close.
#[derive(Debug)]
pub struct JobControl {
    journal: journal::Journal,
}

impl JobControl {
    /// Opens the caller's protected journal directory, made with no access for group or others
    /// when it is missing; a link or a file is no journal.
    pub fn open(journal: &Path) -> Result<Self, Error> {
        journal::Journal::open(journal).map(|journal| JobControl { journal })
    }

    /// The plan of `req` at `now`. It reads the mirror to check the pins and changes nothing.
    pub fn plan(&self, req: &Request, now: Moment) -> Result<Plan, Error> {
        let plan = bind(req.clone(), now)?;
        check::paths(req, self.journal.dir())?;
        check::account(&req.account)?;
        check::pins(req)?;
        Ok(plan)
    }

    /// Plans again, claims the key durably (`Exists` when it was claimed before), then isolates,
    /// arms and execs with the same plan. The first error stops the sequence and is returned; the
    /// claim stays, so a unit that may have started is never taken for gone. A step the host failed
    /// and said why of is kept with its words, the unit is taken back ([`Backend::disarm`]) and the
    /// key gets its one end, [`Cause::Failed`] at no length: `Err(Failed)`. When the unit cannot be
    /// taken back the error is another one, the key keeps no end, and [`JobControl::collect`] takes
    /// the unit back later.
    pub fn launch(&self, req: &Request, now: Moment, backend: &dyn Backend) -> Result<Plan, Error> {
        self.launch_when(req, now, backend, &|| Ok(()))
    }

    /// Launches as [`JobControl::launch`] does and asks `admit` twice: with the key claimed and
    /// nothing made yet, and again with the unit armed, right before `exec`. The word of a refusal
    /// is recorded, the unit is taken back ([`Backend::disarm`]) and the key gets its one end,
    /// [`Cause::Barred`] at no length: `Err(Barred)`, and `exec` was not called. When the unit
    /// cannot be taken back the error is another one, the key keeps no end, and
    /// [`JobControl::collect`] takes the unit back later. A claimed key never launches again.
    pub fn launch_when(
        &self,
        req: &Request,
        now: Moment,
        backend: &dyn Backend,
        admit: &dyn Fn() -> Result<(), Name>,
    ) -> Result<Plan, Error> {
        let plan = self.plan(req, now)?;
        self.journal.claim(&plan)?;
        admit().or_else(|why| self.bar(&plan, &why, backend))?;
        let failed = |error| self.fail(&plan, error, backend);
        backend.isolate(&plan).or_else(failed)?;
        backend.arm(&plan, self.journal.dir()).or_else(failed)?;
        admit().or_else(|why| self.bar(&plan, &why, backend))?;
        backend.exec(&plan).or_else(failed)?;
        Ok(plan)
    }

    /// Bars the start of `plan`: the word first, so a bar cut short is finished and never a start.
    fn bar(&self, plan: &Plan, why: &Name, backend: &dyn Backend) -> Result<(), Error> {
        self.journal.bar(plan, why)?;
        self.take_back(plan, Cause::Barred, why.as_str(), backend)?;
        Err(Error::Barred)
    }

    /// Ends `plan` on a step the host failed and said why of: the words first, so a failure cut
    /// short is finished and never taken for a unit that may run. Any other error says nothing of
    /// the unit and is returned as it is.
    fn fail(&self, plan: &Plan, error: Error, backend: &dyn Backend) -> Result<(), Error> {
        let failed = match error {
            Error::Failed(failed) => failed,
            error => return Err(error),
        };
        let said = failed.to_string();
        self.journal.fail(plan, &said)?;
        self.take_back(plan, Cause::Failed, &said, backend)?;
        Err(Error::Failed(failed))
    }

    /// Takes back the unit of `plan` that never ran, and records its end at no length: barred with
    /// the word `why`, or failed with what the host said.
    fn take_back(
        &self,
        plan: &Plan,
        cause: Cause,
        why: &str,
        backend: &dyn Backend,
    ) -> Result<End, Error> {
        backend.disarm(plan)?;
        let purpose = match cause {
            Cause::Failed => PURPOSE_FAILED,
            _ => PURPOSE_BARRED,
        };
        let start = plan.start.0.to_be_bytes();
        let said = [plan.unit.as_bytes(), &start, why.as_bytes()];
        self.journal.record(End {
            key: plan.request.key,
            unit: plan.unit.clone(),
            start: plan.start,
            empty: plan.start,
            cause,
            exit: None,
            release: Id::of(purpose, &said),
        })
    }

    /// The end of `key`: the recorded one, else what the host authority observes. `Ok(None)`
    /// while the unit is live; `Late` when the unit was empty only after its deadline (the end is
    /// kept all the same).
    pub fn collect(&self, key: Id, backend: &dyn Backend) -> Result<Option<End>, Error> {
        let plan = self.journal.plan(key)?.ok_or(Error::Unknown)?;
        if let Some(end) = self.journal.end(key)? {
            return on_time(&plan, end);
        }
        if let Some(why) = self.journal.barred(key)? {
            return self
                .take_back(&plan, Cause::Barred, why.as_str(), backend)
                .map(Some);
        }
        if let Some(said) = self.journal.failed(key)? {
            return self
                .take_back(&plan, Cause::Failed, &said, backend)
                .map(Some);
        }
        let end = match backend.observe(&plan) {
            Ok(Observation::Live) => return Ok(None),
            Ok(Observation::Empty(end)) => end,
            Ok(Observation::Unknown) | Err(_) => return Err(Error::Unknown),
        };
        self.check_end(&plan, &end)?;
        let end = self.journal.record(end)?;
        on_time(&plan, end)
    }

    /// Requests that the host authority stop `key`, without recording an end. Only a later
    /// [`JobControl::collect`] observing an empty unit records an [`End`].
    pub fn stop(&self, key: Id, backend: &dyn Backend) -> Result<(), Error> {
        self.unless_ended(key, |plan| backend.stop(plan))
    }

    /// Requests that the host authority kill the whole unit of `key` at once. As for [`JobControl::stop`], no end is
    /// recorded: only an empty unit that is observed later is one.
    pub fn kill(&self, key: Id, backend: &dyn Backend) -> Result<(), Error> {
        self.unless_ended(key, |plan| backend.kill(plan))
    }

    fn unless_ended(
        &self,
        key: Id,
        ask: impl FnOnce(&Plan) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let plan = self.journal.plan(key)?.ok_or(Error::Unknown)?;
        if self.journal.end(key)?.is_some() {
            return Ok(());
        }
        ask(&plan)
    }

    /// The recorded end of `key`, without asking any host: `None` until one is recorded.
    pub fn end(&self, key: Id) -> Result<Option<End>, Error> {
        self.journal.end(key)
    }

    /// The word the start of `key` was barred with, when it was barred.
    pub fn barred(&self, key: Id) -> Result<Option<Name>, Error> {
        self.journal.barred(key)
    }

    /// What the host said when it failed to make or start the unit of `key` ([`Failed`], in its
    /// words), when it did.
    pub fn failed(&self, key: Id) -> Result<Option<String>, Error> {
        self.journal.failed(key)
    }

    /// An observed end counts only with the plan's identity and start, an interval that does not
    /// run backwards and a release evidence id of the host: never the job's own key, and the id
    /// the host recorder wrote once it wrote one.
    fn check_end(&self, plan: &Plan, end: &End) -> Result<(), Error> {
        let same = end.key == plan.request.key && end.unit == plan.unit && end.start == plan.start;
        let recorded = self.journal.release(&plan.unit)?;
        let host = end.release != end.key && recorded.is_none_or(|release| release == end.release);
        if same && end.empty >= end.start && host {
            Ok(())
        } else {
            Err(Error::InvalidEnd)
        }
    }
}

/// `request` bound to its unit and its moments from `start`.
fn bind(request: Request, start: Moment) -> Result<Plan, Error> {
    let (term, deadline) = check::window(&request.bounds, start)?;
    Ok(Plan {
        unit: format!("oneiron-job-{}", request.key.to_hex()),
        request,
        start,
        term,
        deadline,
        network: false,
        file_wall: true,
    })
}

fn on_time(plan: &Plan, end: End) -> Result<Option<End>, Error> {
    if end.empty > plan.deadline {
        Err(Error::Late)
    } else {
        Ok(Some(end))
    }
}
