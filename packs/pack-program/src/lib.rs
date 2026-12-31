//! The pack `program` (M2, row m2-run): the Engine runs a builder's program in its worktree and keeps the run.
//!
//! [`verbs::RUN`] keeps the run as its own receipt under the caller's plain work id and its number there (who asked,
//! what, where; `Running`); a work id takes any number of runs. It journals one request to the host's port [`PORT`]:
//! the host reads the worktree's commit, starts `sh -c <command>` there at its next turn, as its own user process
//! beside its loop (the door answers while the program runs), and its answer (the commit, exit code, milliseconds,
//! last lines) reaches [`verbs::OUTCOME`], which only the core calls. A run whose host stopped while the program ran is
//! told "not confirmed" (the operation is never sent again) and is kept as `Cut`. A LANDING in flight when its host
//! stopped is sent again at the start (its own operation [`PORT_LAND`], safe to repeat; row m3-landing-survives-restart).
//! [`verbs::READ`] reads the newest run under a work id and says how it reads; [`verbs::RECEIPTS`] reads every run. A
//! run PASSED only when it ended with exit 0 AND printed the expected lines last.
//! [`verbs::LAND`] takes only a passed run of exactly the handed-in head, from a tree with no change beside that
//! commit, under the row's work id; the landing names that receipt. Else it is refused, as [`words::NO_PASSED_RUN`].
//! THE FENCE (row program-run-fenced): a seat's run goes behind `host.fence.linux_landlock_run`, through the host's
//! sandbox runner (a host where that fence is not proved runs nothing: the run reads `not started` with the refusal by
//! name); its receipt names the fence, and `program.read` shows it with the last line. A seat's landing takes only a
//! receipt that names a fence ([`words::RUN_NOT_FENCED`] for a passed one that names none) and runs the done command
//! on the merged tree behind that fence too. The Owner's own run and landing are his, as the host's user.
//! THE REQUIRED TEST (TEAM4-06): when the work id names a task whose brief names a required test (`done_means`: the
//! command, then its expected output), the landing takes only a passed run of THAT command whose expected output is the
//! brief's (or ends with the brief's lines; the brief's empty output: any); a pass of another command is refused
//! [`words::NOT_THE_REQUIRED_TEST`] and nothing moves. A work id that names no task, and a task whose brief names no
//! command, land on any passed run of the head, as before.
//! [`verbs::HAND_IN`] checks the claim (TEAM-21): a work id that names a task of `tasks` is handed in by the person who
//! holds that task's open try (its `tasks.take`), by the Owner's own act, or by one who has the verb's act power (a
//! member, as shipped; without it a direct call waits for the Owner's word). A task that nobody holds and nobody may
//! take, as a pause leaves it, is opened by no power: all but the Owner are refused [`words::NOT_THE_HOLDER`]. A work
//! id that names no task is plain work and is handed in as before.
//! [`verbs::RESTORE_LANDING`] (TEAM2-05): at a restore of the lane's table, a row that landed and was not finished yet
//! keeps its landing: the branch and the landed commit its copy carried are kept under the row's work id here and read
//! `landed`; nothing is merged or pushed. No role's preset holds it: the Owner's act (the restore is his).
//! THE OWNER'S SCAN (row inside-landing-scans-before-publish): before it publishes a merge, the landing runs the scan
//! command the Owner set as the Setting [`keys::LAND_SCAN`] (RISKY: only his own act sets it, and the act is
//! recorded) on the merged tree and the range of new commits; it publishes only when that exits 0 and writes the scan's
//! last line into the landed record. A hit is refused by name ([`SCAN_HIT`]): nothing is published, the row stays
//! handed in, and the record names the file and line of each hit, never the matched text. No scan set: the landing
//! lands as before and its record says `scan: not set`.
//! THE BUILD AND THE GUARD OF THE MERGED TREE (TEAM3-07): before it publishes, the landing builds every cargo workspace
//! of the merged tree (`cargo build --workspace --all-targets`, in the done command's environment pairs) and then runs
//! the guard command the Owner set as the Setting [`keys::LAND_GUARD`] (set as the scan is) there. A tree that does not
//! build, or a guard that exits other than 0, is refused by name ([`BUILD_RED`], [`GUARD_RED`]): nothing is published,
//! the row is handed back with the compiler's or the guard's own lines. Green: the record says what was built and the
//! guard's last line (`guard: not set` when none is).
//! THE STEPS AFTER THE PUBLISH (row m3-landing-after-and-grade): once the merge is published, the landing runs the after
//! command and then the grade command the Owner set as the Settings [`keys::LAND_AFTER`] and [`keys::LAND_GRADE`] (set
//! as the scan is: RISKY, his own act, recorded), each given the published commit, and writes the last line of each
//! into the landed record (`after: <line>`, `grade: <line>`). A failed after or a red grade does not unpublish: the row
//! stays landed and its `why` names it ([`AFTER_FAILED`], [`GRADE_RED`]); a revert is a later act of a person. None
//! set: the record says `after: not set` and `grade: not set`.
//! THE DECLARED LIST (row lane-land-only-on-matching-proof): the Owner may declare what a place requires of every
//! landing, as the Setting [`keys::LAND_REQUIRED`] (set as the scan is: RISKY, his own act, recorded). In its turn the
//! landing then recomputes the squash, the stamp and every binding on the base as it stands, takes the outside checks
//! only from filings of `program.review` about exactly that commit, reads them again right before the push, and
//! publishes only when every declared step is green. Any other is refused by name ([`REQUIRED_UNMET`]): nothing is
//! published and the row stays handed in. A place that declares nothing lands as before (the module `ahead`).
//! A KEPT JOB (row a-residents-long-command-runs-as-a-kept-job-its-end-wakes-it): a run asked with `job` wakes who
//! started it when it ends, is read while it runs and may be a step of the build cache; [`verbs::STOP`] ends a run by
//! its name (the module [`job`]).
//! WHERE A RUN IS BUILT (row p0-pack-program-clippy-target-cache-and-mem-class-routing): a `cargo clippy` compiles into
//! a target folder of its own, and a run's request names the memory it needs (the module [`bench`]).
//! A BUILDER'S OWN PROGRAM (row a-native-builder-acts-by-programs): what a native builder does to its one task is six
//! verbs that its program calls, each an act of its own, served by the host that runs its turn (the module [`builder`]).

mod ahead;
pub mod bench;
mod body;
pub mod builder;
pub mod files;
pub mod forms;
mod hand_ins;
pub mod job;
pub mod reading;
mod review;

pub use body::{ProgramBody, run_seen};

use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Callers, Declaration, EffectDecl, FileDecl, PortDecl, PortOperation,
    Reach, RolePreset, Undo, VerbDecl, Version, Words, act_power_name, shipped_texts,
};

pub const PACK: Name = Name::new("program");
pub const VERSION: Version = Version::new(0, 17, 0);
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
/// The landing program `program.land` starts in the repository's folder (`sh -c`; its inputs are environment pairs).
pub const LAND_SCRIPT: &str = include_str!("land.sh");

/// The runs kept before receipts, by work id; and which work a sent request belongs to, by the act it was sent under.
pub const RUN_ROW: Name = Name::new("program.run_kept");
/// The receipts, one a run: by work id, a zero byte, and the run's number under it (four bytes, big end first).
pub const RECEIPT_ROW: Name = Name::new("program.receipt");
pub const SENT_ROW: Name = Name::new("program.sent");
/// The landings, by the row's work id; and which landing a sent request belongs to, by the act it was sent under.
pub const LANDING_ROW: Name = Name::new("program.landing_kept");
/// Immutable acceptances, ordered within the task at its exact place.
pub const HAND_IN_ROW: Name = Name::new("program.hand_in_kept");
pub const LAND_SENT_ROW: Name = Name::new("program.land_sent");
pub const EFFECT_ROWS: Name = Name::new("program.rows");
/// The second reading kept under a hand-in's work id (the builder's route and the last reading), and its finding rows:
/// by work id, a zero byte, and the finding's number (four bytes, big end first).
pub const READING_ROW: Name = Name::new("program.reading_kept");
pub const FINDING_ROW: Name = Name::new("program.finding");
/// Outside questions, the caller's replay keys, and each question's ordered filings.
pub const REVIEW_ROW: Name = Name::new("program.review_kept");
pub const REVIEW_KEY_ROW: Name = Name::new("program.review_key");
pub const FILING_ROW: Name = Name::new("program.filing");
/// The forks a vault keeps of the second reader's brief (`BRIEF.md`): a text document with a tree beside it, written by
/// the pack `documents`.
pub const TEXT: Name = Name::new("program.text");

/// The host's process port has five operations: `run`, `land`, `stop`, `output` and `digest`.
pub const PORT: Name = Name::new("program.process");
pub const PORT_RUN: Name = Name::new("program.process.run");
/// THE LANDING SURVIVES A RESTART (row m3-landing-survives-restart): the landing program's own operation, declared
/// safe to repeat. A landing in flight when its host stopped is sent again at the start, under the same act: land.sh
/// keeps its place in the turn, publishes nothing twice (what it pushed before is found on the remote and stands) and
/// the outcome lands on the hand-in it was sent for.
pub const PORT_LAND: Name = Name::new("program.process.land");
/// A kept job's own operations: the end of a run's group of processes, asked of the host (safe to repeat: a group that
/// ended is ended); and what the host answers inside the asking act, the output of a run as it stands and the inputs
/// of a step as they are.
pub const PORT_STOP: Name = Name::new("program.process.stop");
pub const PORT_OUTPUT: Name = Name::new("program.process.output");
pub const PORT_DIGEST: Name = Name::new("program.process.digest");
/// The request's marker host (no host of the network: the port is the machine's own), method and path.
pub const HOST: &str = "@this-machine";
pub const METHOD: &str = "POST";
pub const PATH: &str = "/program/run";

/// The Setting keys of the pack.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The scan command the landing runs on the merged tree before it publishes (one text for `sh -c`; its arguments
    /// the merged tree and the range `<base>..<tip>` of the new commits). Empty by default: no scan set. RISKY: only the
    /// Owner's own act sets it, so no seat names a command the landing runs.
    pub const LAND_SCAN: Name = Name::new("program.land.scan");
    /// The guard command the landing runs on the merged tree before it publishes, after the workspace build (one text
    /// for `sh -c` in the merged tree, in the done command's environment pairs; its arguments the merged tree and the
    /// range `<base>..<tip>`). Empty by default: no guard set. RISKY, as the scan (TEAM3-07).
    pub const LAND_GUARD: Name = Name::new("program.land.guard");
    /// The after command the landing runs once the merge is published (one text for `sh -c` in the repository's folder;
    /// its argument the published commit, also `LAND_COMMIT`). Empty by default: none set. RISKY, as the scan.
    pub const LAND_AFTER: Name = Name::new("program.land.after");
    /// The grade command the landing runs after the after command, the same way. Empty by default. RISKY, as the scan.
    pub const LAND_GRADE: Name = Name::new("program.land.grade");
    /// THE ADMITTED SET (row fence-carries-real-done-command): what the fence of a seat's `program.run` admits beyond
    /// itself, so that a real done command runs (a build, a test, a vault of its own): words apart by blanks,
    /// `read:<folder>` (the toolchain, cargo's home), `write:<folder>` (a target), `tmp:<folder>` (a scratch folder, the
    /// run's own /tmp) and `sockets:local`.
    /// Read at the act's place; the receipt names it. Empty by default: the fence alone. RISKY, as the scan: only the
    /// Owner's own act sets it, so a seat's own request for more is refused.
    pub const RUN_ADMIT: Name = Name::new("program.run.admit");
    /// Per-process address space of a fenced run, in bytes. Zero leaves the host's ceiling in force.
    pub const RUN_MEMORY_BYTES: Name = Name::new("program.run.memory_bytes");
    pub const FUNDING_MAX_NEW_SPEND: Name = Name::new("program.funding.max_new_spend");
    pub const ADMIT_MIN_DISK_HEADROOM_BYTES: Name =
        Name::new("program.admit.min_disk_headroom_bytes");
    pub const ADMIT_MIN_RAM_HEADROOM_BYTES: Name =
        Name::new("program.admit.min_ram_headroom_bytes");
    pub const ADMIT_STALE_REPORT_MS: Name = Name::new("program.admit.stale_report_ms");
    pub const ADMIT_STALE_POLICY: Name = Name::new("program.admit.stale_policy");
    pub const ADMIT_RANK_ORDER: Name = Name::new("program.admit.rank_order");
    pub const STALL_POLICY: Name = Name::new("program.stall.policy");
    pub const STALL_ZERO_PROGRESS_MS: Name = Name::new("program.stall.zero_progress_ms");
    /// The second route (M3 piece 7): the role in `model.roles` a second reading is dispatched on when the ask names
    /// none. Empty by default: no second route is set. Which model sits on it is set in `model.roles`.
    pub const READING_ROUTE: Name = Name::new("program.reading.route");
    /// Owner's JSON list of outside referees by place, phase and policy.
    pub const REVIEW_POLICY: Name = Name::new("program.review.policy");
    /// THE DECLARED LIST (row lane-land-only-on-matching-proof): the Owner's JSON list of what each place requires of
    /// its landings, `[{"place":..,"client":{"path","sha256","door","reader"},"steps":[{"name","inputs","members"}]}]`.
    /// Empty by default: no place requires a step beyond those above. RISKY, as the scan.
    pub const LAND_REQUIRED: Name = Name::new("program.land.required");
}

/// The name a landing is refused by when the Owner's scan hits: written at the head of the row's `why`.
pub const SCAN_HIT: &str = "land.scan_hit";
/// The names a landing is refused by when the merged tree does not build (`cargo build --workspace --all-targets` of a
/// cargo workspace in it) and when the guard the Owner set exits other than 0 on it (TEAM3-07): written at the head of
/// the row's `why`, the compiler's or the guard's own lines after it; nothing is published, the row is handed back.
pub const BUILD_RED: &str = "land.build_red";
pub const GUARD_RED: &str = "land.guard_red";
/// The name a landing is refused by when a step its place declares required is missing, not installed, not configured,
/// unanswered, rejecting or judged on something else than what would be pushed: written at the head of the row's `why`,
/// each such step and its cause after it; nothing is published, the row stays handed in.
pub const REQUIRED_UNMET: &str = "land.required_unmet";
/// The names a landed record's `why` gives an after command that exited other than 0, and a grade that did (red): the
/// merge stays published and the row landed.
pub const AFTER_FAILED: &str = "land.after_failed";
pub const GRADE_RED: &str = "land.grade_red";

pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Write: keep the run and ask the host to start the program.
    pub const RUN: Name = Name::new("program.run");
    /// Write: end a run by its name (its receipt), its whole group of processes with it, and keep who stopped it. The
    /// one who started it; anyone else holds the act power `program.power.stop`.
    pub const STOP: Name = Name::new("program.stop");
    /// Read: the newest run under a work id.
    pub const READ: Name = Name::new("program.read");
    /// Read: every run under a work id, each its own receipt, the first first.
    pub const RECEIPTS: Name = Name::new("program.receipts");
    /// The entry only the core calls: what became of the run.
    pub const OUTCOME: Name = Name::new("program.outcome");
    /// Write: the row holds its branch and head commit and reads handed-in.
    pub const HAND_IN: Name = Name::new("program.hand_in");
    /// Read: the exact place's stamp and, optionally, one task's acceptances.
    pub const HAND_IN_CUT: Name = Name::new("program.hand_in_cut");
    /// Write: the Engine merges the handed-in branch, scans before any push, pushes, and keeps the commit on the row.
    pub const LAND: Name = Name::new("program.land");
    /// Read: the landing kept under a row's work id.
    pub const LANDING: Name = Name::new("program.landing");
    /// Write: at a restore of the table, a landing the row's copy carried (its branch and landed commit) is kept
    /// under the row's work id and reads landed; nothing is merged or pushed (TEAM2-05).
    pub const RESTORE_LANDING: Name = Name::new("program.restore_landing");
    /// Write: a second reading of a handed-in row, dispatched as one model call on a route that is not the builder's;
    /// its findings come back as rows under the row's work id (M3 piece 7).
    pub const SECOND_READING: Name = Name::new("program.second_reading");
    /// Read: the reading kept under a hand-in's work id, how many findings it left, and its finding rows.
    pub const READING: Name = Name::new("program.reading");
    pub const REVIEW: Name = Name::new("program.review");
    pub const REVIEW_READ: Name = Name::new("program.review_read");
}

/// What the hand-in reads of `tasks` (TEAM-21), inside the caller's act, and the words that say the work id names no
/// task here.
pub mod tasks {
    use core_pack_api::base::register::Name;
    /// A task's Memory entity, for checking visibility and exact place.
    pub const TASK: Name = Name::new("tasks.task");
    /// Read: one task, with the holder of its open try.
    pub const GET: Name = Name::new("tasks.get");
    pub const LIST: Name = Name::new("tasks.list");
    /// `tasks.get` found no task of that id that the caller may see.
    pub const NO_SUCH_TASK: Name = Name::new("tasks.no_such_task");
    /// The Gate's words for a verb that is not in the vault's table (the pack `tasks` is not installed).
    pub const NO_SUCH_VERB: Name = Name::new("gate.no_such_verb");
    pub const PACK_NOT_INSTALLED: Name = Name::new("gate.pack_not_installed");
}

pub mod words {
    use core_pack_api::base::register::Name;
    pub const INPUT_UNREADABLE: Name = Name::new("program.input_unreadable");
    pub const NO_SUCH_RUN: Name = Name::new("program.no_such_run");
    pub const NO_SUCH_ENTRY: Name = Name::new("program.no_such_entry");
    /// Nothing is handed in under the work id: there is no branch to land.
    pub const NOT_HANDED_IN: Name = Name::new("program.not_handed_in");
    /// The landing found no passed run (exit 0 with the expected output) of exactly the handed-in head under the
    /// row's work id: nothing was merged or pushed.
    pub const NO_PASSED_RUN: Name = Name::new("program.no_passed_run");
    /// The work id names a task that the caller does not hold (another holds its open try, or nobody does): only its
    /// holder hands it in (TEAM-21). Nothing is handed in.
    pub const NOT_THE_HOLDER: Name = Name::new("program.not_the_holder");
    /// The work id names a task whose claim `tasks.get` did not give: nothing is handed in.
    pub const CLAIM_UNREAD: Name = Name::new("program.claim_unread");
    pub const MOVED_SINCE_READ: Name = Name::new("program.moved_since_read");
    /// A second reading names no route and the Setting `program.reading.route` is empty: nothing is dispatched.
    pub const NO_SECOND_ROUTE: Name = Name::new("program.no_second_route");
    /// A second reading asked on the route the builder handed in with: nothing is dispatched.
    pub const SAME_ROUTE: Name = Name::new("program.same_route");
    /// The reader's answer has no `finding:` line and no `verdict:` line, or does not read: nothing is kept.
    pub const READING_UNUSABLE: Name = Name::new("program.reading_unusable");
    /// The landing of a seat found a passed run of the handed-in head that names no fence (it ran outside the sandbox
    /// runner: the Owner's own, or kept before runs were fenced) and none that names one: nothing was merged or
    /// pushed; the seat runs the done command again (row program-run-fenced).
    pub const RUN_NOT_FENCED: Name = Name::new("program.run_not_fenced");
    /// The work id names a task whose brief names a required test (`done_means`: its command, then its expected output),
    /// and every passed run of the handed-in head ran another command, or held another expected output (TEAM4-06):
    /// nothing was merged or pushed; the seat runs the required test, then lands.
    pub const NOT_THE_REQUIRED_TEST: Name = Name::new("program.not_the_required_test");
    /// The work id names a task whose brief `tasks.get` did not give the landing: nothing was merged or pushed.
    pub const REQUIRED_TEST_UNREAD: Name = Name::new("program.required_test_unread");
    pub const REVIEW_REFUSED: Name = Name::new("program.review_refused");
    /// The Setting `program.land.required` does not read as a declared list: nothing was merged or pushed.
    pub const REQUIRED_LIST_UNREAD: Name = Name::new("program.required_list_unread");
    /// A builder's act was called by no program of an open native turn of the caller's own: nothing was done.
    pub const NO_BUILDER_TURN: Name = Name::new("program.no_builder_turn");
    /// A call that a builder's act made has no answer to go on: it waits for the Owner's yes, or its answer is gone.
    pub const NOT_ANSWERED: Name = Name::new("program.not_answered");
    /// A verb asked to stop a run that its own caller did not start: nothing was stopped.
    pub const NOT_THE_STARTER: Name = Name::new("program.not_the_starter");
    /// A step's inputs changed while it ran: its result is not stored.
    pub const INPUTS_CHANGED: Name = Name::new("program.inputs_changed");
    pub const ADMIT_QUEUED: Name = Name::new("program.admit_queued");
    pub const ADMIT_STALE_FACTS: Name = Name::new("program.admit_stale_facts");
    pub const PAID_FUNDING_REQUIRED: Name = Name::new("program.paid_funding_required");
    pub const FENCE_STALE_AUTHORITY: Name = Name::new("program.fence_stale_authority");
    pub const STALL_WEDGED: Name = Name::new("program.stall_wedged");
    pub const ERRORS: &[Name] = &[
        ADMIT_QUEUED,
        ADMIT_STALE_FACTS,
        PAID_FUNDING_REQUIRED,
        FENCE_STALE_AUTHORITY,
        STALL_WEDGED,
        INPUT_UNREADABLE,
        NO_SUCH_RUN,
        NO_SUCH_ENTRY,
        NOT_HANDED_IN,
        NO_PASSED_RUN,
        NOT_THE_HOLDER,
        CLAIM_UNREAD,
        MOVED_SINCE_READ,
        NO_SECOND_ROUTE,
        SAME_ROUTE,
        READING_UNUSABLE,
        RUN_NOT_FENCED,
        NOT_THE_REQUIRED_TEST,
        REQUIRED_TEST_UNREAD,
        REVIEW_REFUSED,
        REQUIRED_LIST_UNREAD,
        NO_BUILDER_TURN,
        NOT_ANSWERED,
        NOT_THE_STARTER,
        INPUTS_CHANGED,
    ];
}

fn admission_keys() -> [KeyDecl; 9] {
    [
        KeyDecl::new(
            keys::RUN_MEMORY_BYTES,
            Value::Int(0),
            Value::Int(0),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
        KeyDecl::new(
            keys::FUNDING_MAX_NEW_SPEND,
            Value::Int(0),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
        KeyDecl::new(
            keys::ADMIT_MIN_DISK_HEADROOM_BYTES,
            Value::Int(2 * 1024 * 1024 * 1024),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
        KeyDecl::new(
            keys::ADMIT_MIN_RAM_HEADROOM_BYTES,
            Value::Int(1024 * 1024 * 1024),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
        KeyDecl::new(
            keys::ADMIT_STALE_REPORT_MS,
            Value::Int(60_000),
            Value::Int(1_000),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
        KeyDecl::new(
            keys::ADMIT_STALE_POLICY,
            Value::Text("reprobe".into()),
            Value::Text("reprobe".into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
        KeyDecl::new(
            keys::ADMIT_RANK_ORDER,
            Value::Text("home_prepaid_warm_first".into()),
            Value::Text("home_prepaid_warm_first".into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
        KeyDecl::new(
            keys::STALL_POLICY,
            Value::Text("inspect_checkpoint_terminate".into()),
            Value::Text("inspect_checkpoint_terminate".into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
        KeyDecl::new(
            keys::STALL_ZERO_PROGRESS_MS,
            Value::Int(300_000),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
        .risky(),
    ]
}

pub fn declaration() -> Declaration {
    use forms::names as form;
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(RUN_ROW, RUN_ROW, Shape::Table),
        KindDecl::new(SENT_ROW, SENT_ROW, Shape::Table),
        KindDecl::new(LANDING_ROW, LANDING_ROW, Shape::Table),
        KindDecl::new(HAND_IN_ROW, HAND_IN_ROW, Shape::Table).read_by(ReaderRule::AnyoneInThePlace),
        KindDecl::new(LAND_SENT_ROW, LAND_SENT_ROW, Shape::Table),
        KindDecl::new(RECEIPT_ROW, RECEIPT_ROW, Shape::Table),
        KindDecl::new(READING_ROW, READING_ROW, Shape::Table),
        KindDecl::new(FINDING_ROW, FINDING_ROW, Shape::Table),
        KindDecl::new(REVIEW_ROW, REVIEW_ROW, Shape::Table),
        KindDecl::new(REVIEW_KEY_ROW, REVIEW_KEY_ROW, Shape::Table),
        KindDecl::new(FILING_ROW, FILING_ROW, Shape::Table),
    ];
    // The one text a request carries, which a vault may fork (`documents.edit` by pack and path).
    let (text, preset) = shipped_texts(TEXT, &[reading::BRIEF_FILE]);
    d.kinds.push(text);
    d.definitions = vec![preset];
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    let command = |key| {
        KeyDecl::new(
            key,
            Value::Text(String::new()),
            Value::Text(String::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky()
    };

    d.keys = vec![
        command(keys::LAND_SCAN),
        command(keys::LAND_GUARD),
        command(keys::LAND_AFTER),
        command(keys::LAND_GRADE),
        // A run is fenced as its own place says.
        command(keys::RUN_ADMIT).at(&[PlaceKind::Vault, PlaceKind::Project]),
        command(keys::REVIEW_POLICY),
        command(keys::LAND_REQUIRED),
        KeyDecl::new(
            keys::READING_ROUTE,
            Value::Text(String::new()),
            Value::Text(String::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault]),
    ];
    d.keys.extend(admission_keys());
    d.act_powers = vec![
        ActPowerDecl::open(verbs::HAND_IN),
        ActPowerDecl::shut(verbs::LAND, Loss::SecretLeaving),
        ActPowerDecl::open(verbs::STOP),
    ];
    // No look-up, and never sent again: a program whose host stopped while it ran is not started a second time.
    // The core closes that send not confirmed, and the run is kept as cut.
    let run_op = PortOperation::new(PORT_RUN, Reach::EffectOutside, form::REQUEST, form::ANSWER);
    // The landing is sent again after a stop (row m3-landing-survives-restart): land.sh does no more the second time.
    let land_op = PortOperation {
        safe_to_repeat: true,
        ..PortOperation::new(PORT_LAND, Reach::EffectOutside, form::REQUEST, form::ANSWER)
    };
    d.ports_offered = vec![
        PortDecl::new(PORT, form::REQUEST, form::ANSWER)
            .with(run_op)
            .with(land_op)
            .with(PortOperation {
                safe_to_repeat: true,
                ..PortOperation::new(PORT_STOP, Reach::EffectOutside, form::REQUEST, form::ANSWER)
            })
            .with(
                PortOperation::new(PORT_OUTPUT, Reach::Inside, form::REQUEST, form::ANSWER)
                    .host_filled(),
            )
            .with(
                PortOperation::new(PORT_DIGEST, Reach::Inside, form::REQUEST, form::ANSWER)
                    .host_filled(),
            ),
    ];
    d.never_sent_again = vec![(PORT, PORT_RUN)];
    let mut run = VerbDecl::write(
        verbs::RUN,
        form::RUN_ARGS,
        form::STARTED,
        REVERSIBLE_WORK,
        Undo::OneWay,
        &[EFFECT_ROWS],
    )
    .calling(PORT, PORT_RUN)
    .calling(PORT, PORT_DIGEST);
    run.on_outcome = Some(verbs::OUTCOME);
    // The run's own outcome tells what the stop came to; its entry is not told of the stop's.
    let stop = VerbDecl::write(
        verbs::STOP,
        form::JOB,
        form::RUN_SEEN,
        REVERSIBLE_WORK,
        Undo::OneWay,
        &[EFFECT_ROWS],
    )
    .calling(PORT, PORT_STOP);
    let outcome = VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            verbs::OUTCOME,
            form::OUTCOME,
            form::NOTHING,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_ROWS],
        )
        .calling(PORT, PORT_DIGEST)
        .calling(PORT, PORT_OUTPUT)
    };
    let hand_in = VerbDecl::write(
        verbs::HAND_IN,
        form::HAND_IN_ARGS,
        form::HAND_IN_SEEN,
        REVERSIBLE_WORK,
        Undo::OneWay,
        &[EFFECT_ROWS],
    );
    // The landing is a program of the pack's own (land.sh) started through the same port.
    let mut land = VerbDecl::write(
        verbs::LAND,
        form::LAND_ARGS,
        form::LANDING_SEEN,
        REVERSIBLE_WORK,
        Undo::OneWay,
        &[EFFECT_ROWS],
    )
    .calling(PORT, PORT_LAND);
    land.on_outcome = Some(verbs::OUTCOME);
    let restore_landing = VerbDecl::write(
        verbs::RESTORE_LANDING,
        form::RESTORE_LANDING_ARGS,
        form::LANDING_SEEN,
        REVERSIBLE_WORK,
        Undo::OneWay,
        &[EFFECT_ROWS],
    );
    d.verbs = vec![
        run,
        stop,
        VerbDecl::read(verbs::READ, form::READ_ARGS, form::RUN_SEEN).calling(PORT, PORT_OUTPUT),
        VerbDecl::read(verbs::RECEIPTS, form::WORK, form::RUNS_SEEN),
        outcome,
        hand_in,
        VerbDecl::read(
            verbs::HAND_IN_CUT,
            form::HAND_IN_CUT_ARGS,
            form::HAND_IN_CUT_SEEN,
        ),
        land,
        VerbDecl::read(verbs::LANDING, form::WORK, form::LANDING_SEEN),
        restore_landing,
        VerbDecl::write(
            verbs::SECOND_READING,
            form::READING_ARGS,
            form::READING_SEEN,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_ROWS],
        ),
        VerbDecl::read(verbs::READING, form::WORK, form::READING_SEEN),
        VerbDecl::write(
            verbs::REVIEW,
            form::REVIEW_ARGS,
            form::REVIEW_RECEIPT,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_ROWS],
        ),
        VerbDecl::read(verbs::REVIEW_READ, form::REVIEW_READ, form::REVIEW_SEEN),
    ];
    d.grant_asked.powers.insert(verbs::OUTCOME);
    // The hand-in reads the claim of the task its work id names (TEAM-21): every holder on the way of that inner read
    // holds `tasks.get`, this pack's Grant too, with the read that reaches the task row's place (without it the row is
    // narrowed away and every task would read as none).
    d.grant_asked.powers.insert(tasks::GET);
    d.grant_asked.powers.insert(tasks::LIST);
    d.grant_asked
        .powers
        .insert(core_pack_api::decls::grant::powers::READ);
    // A kept job's start looks its step up inside the starter's act; its end, an act of the pack, stores it and wakes.
    d.grant_asked.powers.extend([
        job::cache::KEY,
        job::cache::LOOKUP,
        job::cache::STORE,
        job::WAKE,
    ]);
    // The second reading's model call runs inside the asker's act (as the Dreamer's): every holder on the way narrows
    // model-routing's four calls, so the pack holds them too.
    d.grant_asked.powers.extend(reading::outside::POWERS);
    d.requests.shapes = vec![RequestShape {
        host: HOST.into(),
        method: METHOD.into(),
        path: PATH.into(),
        class: RequestClass::Send,
    }];
    d.words = Words {
        purposes: vec![Name::new(hand_ins::PURPOSE.as_str())],
        receipt_words: Vec::new(),
        error_words: words::ERRORS.to_vec(),
        role_presets: vec![RolePreset {
            role: MEMBER,
            powers: vec![
                verbs::RUN,
                verbs::STOP,
                verbs::READ,
                verbs::RECEIPTS,
                verbs::HAND_IN,
                act_power_name(verbs::HAND_IN.as_str()).expect("program.power.hand_in"),
                verbs::HAND_IN_CUT,
                verbs::LAND,
                verbs::LANDING,
                verbs::SECOND_READING,
                verbs::READING,
            ],
        }],
    };
    files::declare(&mut d);
    builder::declare(&mut d);
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of(reading::BRIEF_FILE, reading::BRIEF.as_bytes()),
    ];
    d
}

pub fn body() -> ProgramBody {
    ProgramBody
}

/// Every form the declaration names, with its Rust type.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

#[cfg(test)]
mod tests;
