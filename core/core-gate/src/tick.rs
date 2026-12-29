//! G7-tick: `Gate::tick` (step 2, 4.4 `tick`): the host's clock. Replica (has this copy joined)
//! -> Schedule (what is due) and the markers (a held act whose ask has settled; index work owed;
//! a wait whose signal has arrived in the feed) -> Run (claim it for this machine) -> `call` for
//! each, judged again as it fires -> Schedule (the next due time) -> Line (settle a hold whose
//! effect is confirmed).
//!
//! SEAM (keep the names and signatures): [`TickBudget`], [`TickReport`], [`Gate::tick`].
//!
//! The tick is an ordered list of small steps ([`STEPS`]), each a function of its own that takes
//! the Gate and one [`Pass`] (the times, the budget, the report). Each step reads the newest
//! snapshot, does at most what the budget still allows, commits through `commit::commit_at`, and
//! adds to the report. A step that fails does not stop the tick: its refusal goes into the report
//! and the next step runs. Nothing a step owes another is handed down: it is a row or a marker
//! (step 2, 4.4, "a marker, not a callback").
//!
//! For the other builders (all `pub(crate)`):
//! - [`tick_with`]`(gate, times, budget, core_jobs)`: the tick with another table of the core's
//!   jobs that are not verbs (tests); [`due::CORE_JOBS`] is the one `tick` uses. Each entry names
//!   its move, whether it may be taken again, and the declaration the core's declaration lacks
//!   (`NOTES-J2.md` lists them for `tables.rs`).
//! - [`due::jobs_here`]: the jobs that may run here, with that table laid over the tables' jobs.
//! - [`markers::MARKERS`]: the marker families this tick drains, in order, each with its drain.
//! - [`land`] and [`CoreCommit`]: one commit of the core's own work, with its receipt.
//!
//! Many commits, not one: see `NOTES-G7-TICK.md`, "One tick, many commits", and `NOTES-J2.md`.

pub(crate) mod deposits;
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub mod due;
#[cfg(not(feature = "opened_for_its_tests"))]
pub(crate) mod due;
mod erase;
pub(crate) use erase::JOB_ERASE_SWEEP;
pub(crate) mod hear;
mod markers;
pub(crate) mod model_ids;
mod owed;
pub(crate) mod pack_work;
pub(crate) mod peer_receipt_lines;
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub mod people_jobs;
#[cfg(not(feature = "opened_for_its_tests"))]
pub(crate) mod people_jobs;
mod settle;
pub(crate) mod standing_access;
mod test_runs;
mod texts;
pub(crate) mod tiers;
#[cfg(test)]
mod hear_kept_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_round3;
mod upkeep;
mod waits;

#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub use due::{CORE_JOBS, CoreJob};
#[cfg(not(feature = "opened_for_its_tests"))]
pub(crate) use due::{CORE_JOBS, CoreJob};
#[cfg_attr(not(test), allow(unused_imports, reason = "the door of a holder who lets an owed outcome go: no verb calls it yet (TRIAL[join-T12-let-go])"))]
pub(crate) use markers::{FeedRecency, RunnableVectorLook};
pub(crate) use markers::{OUTCOME_LET_GO, OUTCOME_PACK_REMOVED, end_owed_outcome};

use crate::commit;
use crate::types::{ActHeader, CallId, CommitDone, CommitPlan, Origin, Receipt, ReceiptEnd, Times};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_decls::grant::Holder;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Marker, Op};
use core_vault::SignedAct;

/// How much one tick may do (the host's budget; "A host calls housekeeping(budget) on its own tick").
#[derive(Clone, Copy, Debug)]
pub struct TickBudget {
    /// At most this many acts and pieces of owed work in one tick.
    pub max_steps: usize,
}

impl Default for TickBudget {
    fn default() -> Self {
        TickBudget { max_steps: 256 }
    }
}

/// What one tick did.
#[derive(Clone, Debug, Default)]
pub struct TickReport {
    /// The receipts of the acts this tick ran or ended.
    pub receipts: Vec<Receipt>,
    /// What was refused on the way (a firing that was judged again and refused, a marker whose
    /// work could not be done).
    pub refused: Vec<Refusal>,
    /// How many pieces of owed work were drained (vectors filled, index entries built, held acts
    /// resumed or dropped, acts held aside tried again).
    pub drained: usize,
    /// The next moment something is due, so that a host can sleep until then.
    pub next_wake: Option<Moment>,
    /// True when the budget ran out before everything due was done.
    pub more: bool,
}

impl Gate {
    // CHOICE[C48]: only the Gate starts work; every piece of work owed below it reaches `tick` as a marker or a due row.
    pub fn tick(&mut self, times: Times, budget: TickBudget) -> TickReport {
        tick_with(self, times, budget, CORE_JOBS)
    }

    /// Row m3-write-cost-flat-in-a-big-store: the flag a host's door raises while a line waits to be answered, handed
    /// to the ticks from now on (`None`: no tick yields). A tick that sees it raised does what a read may depend on
    /// (the markers: index work owed, held acts, settled asks) and then stops at the next piece of its background
    /// work with `more`, so that a write never waits behind the tick after the write before it.
    pub fn yield_to_door(&mut self, door: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>) {
        self.door_waiting = door;
    }
}

/// The words this module adds to the Gate's (`crate::words` joins them at the merge).
pub mod words {
    use core_base::register::Name;
    /// A job the core declares fell due and the tick's table of the core's own moves has none for
    /// it: it is not a verb either, so nothing can run it.
    pub const NO_CORE_MOVE: Name = Name::new("gate.no_core_move");
    /// A marker's key does not read as what its work names (a row key, an id).
    pub const MARKER_UNREADABLE: Name = Name::new("gate.marker_unreadable");
    /// A held act's ask ended without a go and without a word of its own (a deny).
    pub const ASK_DENIED: Name = Name::new("gate.ask_denied");
    /// A Setting the tick needs could not be read; the upkeep it governs did not run.
    pub const SETTING_UNREADABLE: Name = Name::new("gate.setting_unreadable");
    /// A firing was refused because its armer no longer holds the power (SC-7): the line of the
    /// report that tells the armer and the project's lead.
    pub const FIRING_REFUSED: Name = Name::new("gate.firing_refused");
    /// A pack's own test run failed: the line of the report that says what failed. The verdict is recorded.
    pub const TEST_RUN_FAILED: Name = Name::new("gate.test_run_failed");
    /// A job wanted once in the vault is due and no machine is the home in force (card T13: no
    /// pick, and the machine that made the vault is out): it waits for a pick or a hand-over.
    pub const NO_HOME_IN_FORCE: Name = Name::new("gate.no_home_in_force");

    pub fn words() -> Vec<Name> {
        vec![NO_CORE_MOVE, MARKER_UNREADABLE, ASK_DENIED, SETTING_UNREADABLE, FIRING_REFUSED, TEST_RUN_FAILED, NO_HOME_IN_FORCE]
    }
}

/// The purpose of the ids the tick makes: the call id of each of its commits, the act id of a
/// firing, the worker that holds a try of this boot.
pub const PURPOSE_TICK: Purpose = Purpose::new("gate.tick");

/// The purposes the tick makes ids under (for `tables.rs`, whose `tick_purposes` lists the same
/// one until its owner switches to this function).
#[cfg_attr(not(test), allow(dead_code, reason = "joined by `tables.rs`, whose owner switches `tick_purposes` to it"))]
pub(crate) fn purposes() -> Vec<Purpose> {
    vec![PURPOSE_TICK]
}

/// New claims, renewals and sends use one Setting. The old spelling is an input only.
pub(crate) fn lease_key() -> Name {
    core_run::KEY_LEASE_MS
}

/// A Setting of milliseconds or bytes in force at this machine, as a whole number. `default` is
/// the declaration's own default, read when the tables in force declare no such key (a Gate made
/// with the tables of a test).
pub(crate) fn number_in_force(gate: &Gate, key: &Name, default: i64) -> Result<u64, Refusal> {
    if gate.tables.keys.get(key).is_none() {
        return u64::try_from(default).map_err(|_| Refusal::new(words::SETTING_UNREADABLE, format!("{key} has no default above zero")));
    }
    bound_in_force(gate, key)?.ok_or_else(|| Refusal::new(words::SETTING_UNREADABLE, format!("{key} is not a whole number above zero")))
}

/// A bound of bytes in force at this machine whose key has an absent value (card T30): `None` while no Setting
/// sets one, and when the tables in force declare no such key.
pub(crate) fn bound_in_force(gate: &Gate, key: &Name) -> Result<Option<u64>, Refusal> {
    if gate.tables.keys.get(key).is_none() {
        return Ok(None);
    }
    let at = core_setting::ReadAt { machine: Some(gate.machine), ..core_setting::ReadAt::vault() };
    let in_force = core_setting::value_in_force(&gate.store.snapshot(), &gate.tables.keys, key, &at)?.value;
    if in_force == core_decls::setting::Value::Absent {
        return Ok(None);
    }
    in_force
        .as_int()
        .and_then(|n| u64::try_from(n).ok())
        .filter(|n| *n > 0)
        .map(Some)
        .ok_or_else(|| Refusal::new(words::SETTING_UNREADABLE, format!("{key} is not a whole number above zero")))
}

/// Translate explicit slots, not defaults. A machine row under either spelling beats a
/// vault row under either spelling. A disagreement at one place needs an explicit fix;
/// neither a stamp nor the order in which the acts arrived can choose the lease.
pub(crate) fn lease_ms(gate: &Gate) -> Result<u64, Refusal> {
    use core_rows::store::View;
    use core_setting::{
        ReadAt, SettingPlace, SlotStanding, Source, pin_value_row_key, value_row_key,
    };
    let view = gate.store.snapshot();
    let keys = &gate.tables.keys;
    let mut lease = core_run::LEASE_MS_DEFAULT as u64;
    for machine in [None, Some(gate.machine)] {
        let place = machine.map_or(SettingPlace::Vault, SettingPlace::Machine);
        let at = ReadAt {
            machine,
            ..ReadAt::vault()
        };
        let explicit = |key: Name| -> Result<Option<u64>, Refusal> {
            if view.get(&value_row_key(&key, &place)).is_none()
                && view.get(&pin_value_row_key(&key, &place)).is_none()
            {
                return Ok(None);
            }
            let value = core_setting::value_in_force(&view, keys, &key, &at)?;
            if value.standing != SlotStanding::Settled {
                return Err(Refusal::new(
                    words::SETTING_UNREADABLE,
                    format!("{key} at {place:?} is {:?}", value.standing),
                ));
            }
            if value.source == Source::Row(place) || value.source == Source::Pin(place) {
                return core_run::lease_ms_of(&value.value).map(Some);
            }
            Ok(None)
        };
        let new = explicit(lease_key())?;
        let old = explicit(crate::tables::keys::TRY_LEASE_MS)?;
        if let (Some(a), Some(b)) = (new, old)
            && a != b
        {
            return Err(Refusal::new(
                words::SETTING_UNREADABLE,
                format!(
                    "at {place:?} run.lease_ms={a} conflicts with run.try_lease_ms={b}; resolve"
                ),
            ));
        }
        if let Some(ms) = new.or(old) {
            lease = ms;
        }
    }
    Ok(lease)
}

/// How long a non-home machine waits after an executor's lease ends before taking work over.
pub(crate) fn take_over_wait_ms(gate: &Gate) -> Result<u64, Refusal> {
    if gate.tables.keys.get(&core_run::KEY_TAKE_OVER_WAIT_MS).is_none() {
        return Ok(core_run::TAKE_OVER_WAIT_MS_DEFAULT as u64);
    }
    let at = core_setting::ReadAt {
        machine: Some(gate.machine),
        ..core_setting::ReadAt::vault()
    };
    let in_force = core_setting::value_in_force(
        &gate.store.snapshot(),
        &gate.tables.keys,
        &core_run::KEY_TAKE_OVER_WAIT_MS,
        &at,
    )?
    .value;
    core_run::take_over_wait_ms_of(&in_force)
}

/// The verb named on the receipt of the tick's own bookkeeping (the feed reader's cursor).
pub const VERB_TICK: Name = Name::new("gate.tick");

/// One step of the tick: its name (for the notes and the tests) and its function.
pub(crate) struct Step {
    pub name: &'static str,
    pub run: fn(&mut Gate, &mut Pass<'_>),
}

/// The steps, in the design's order (step 2, 4.4, the row `tick`; the brief's items 1 to 8).
/// Drains any group-commit batch whose `gate.data.commit_window_ms` window has elapsed and
/// advances off-path `SLH-DSA-SHA2-256s` archival signing within the tick's budget.
fn group_commit_step(gate: &mut Gate, pass: &mut Pass<'_>) {
    if !gate.has_pending_group_work() {
        return;
    }
    if gate
        .group_commit_due_at()
        .is_some_and(|due| pass.times.recording >= due)
        && pass.take()
    {
        match gate.flush_group_commit(commit::FlushReason::WindowElapsed, pass.times) {
            Ok(report) => {
                let mut landed = 0usize;
                for outcome in report.outcomes {
                    if let commit::SlotOutcomeStatus::Committed { receipt, .. } = outcome.status {
                        pass.report.receipts.push(receipt);
                        landed += 1;
                    }
                }
                if landed > 0 {
                    pass.drained(landed);
                }
            }
            Err(r) => pass.refuse(r),
        }
    }
    if gate.pending_archival_batches() > 0 && pass.take() {
        match gate.flush_archival_signatures(pass.times) {
            Ok(sealed) if sealed > 0 => pass.drained(sealed),
            Ok(_) => {}
            Err(r) => pass.refuse(r),
        }
    }
}

pub(crate) const STEPS: &[Step] = &[
    // 1. Has this copy joined: the join's own marker first, so every later step reads the copy as it is now.
    Step { name: "joined", run: markers::copy_joined },
    // N4=B: flush elapsed group-commit windows and off-path SLH-DSA archival signatures without blocking writers.
    Step { name: "group_commit", run: group_commit_step },
    // 2. The markers, each drained by its notion's own function (markers::MARKERS).
    Step { name: "markers", run: markers::drain_all },
    // Need G2, before what is due: a pack that hears has its job armed when a change waits to be told.
    Step { name: "hear", run: hear::arm_hearing },
    // 3. What is due: claim, fire as an act, close the try, answer the Schedule.
    Step { name: "due", run: due::run_due },
    // Need G4: the queued work of packs' own kinds, each try claimed, run as the pack's own act and ended.
    Step { name: "pack_work", run: pack_work::run_queued },
    // 4. Waits that wake: the Gate's feed reader, then Run's `waking`.
    Step { name: "waits", run: waits::wake_waits },
    // 5. The open tries whose Grant was taken back, closed as revoked (the ruling "a Grant taken back
    //    ends a reserved job and a running job"; it stays inside this step); then claims whose lease
    //    ran out; tries of a fence that no longer stands.
    Step { name: "lapsed", run: waits::lapsed_claims },
    // 6. Line, Grant, Secret: a confirmed effect's hold settled, Grants that ran out, lends past their cutoff.
    Step { name: "settle", run: settle::settle_holds },
    Step { name: "lapse", run: settle::lapse_grants },
    Step { name: "lend_cutoff", run: settle::end_lends_at_cutoff },
    // The files of the packs' texts that changed under a branch of this vault's: staged beside it, and put to an Owner.
    Step { name: "texts", run: texts::updates },
    // Objective 52: the mover. A page of the things that have large files is asked of the port `store.tier_of`,
    // and each file told other pairs moves by the Store's one way to move.
    Step { name: "tiers", run: tiers::move_tiers },
    // 7. Upkeep of the Store.
    Step { name: "store", run: upkeep::store_upkeep },
    // 8. When to wake next.
    Step { name: "next_wake", run: upkeep::next_wake },
];

/// The microseconds this process spent in each step of its ticks, in the order of [`STEPS`] (row
/// m3-write-cost-flat-in-a-big-store): a host shows them on its loop's clock.
static STEP_TIMES: [std::sync::atomic::AtomicU64; 16] = [const { std::sync::atomic::AtomicU64::new(0) }; 16];

/// Each step of the tick by its name, with the microseconds this process spent in it.
pub fn step_times() -> Vec<(&'static str, u64)> {
    STEPS.iter().enumerate().map(|(at, step)| (step.name, STEP_TIMES[at].load(std::sync::atomic::Ordering::Relaxed))).collect()
}

opened! {
/// One tick, with the table of the core's jobs that are not verbs handed in.
pub fn tick_with(gate: &mut Gate, times: Times, budget: TickBudget, core_jobs: &[CoreJob]) -> TickReport {
    run_steps(gate, times, budget, core_jobs, None)
}
}

/// The recheck of the Grants of this machine's open tries, alone and with no budget: what `open`
/// runs before Run's recovery of an earlier process's tries (the ruling "a Grant taken back ends a
/// reserved job and a running job": such a try ends as revoked, not as lapsed or unconfirmed).
/// Gives what was refused on the way; a refusal does not stop the open.
pub(crate) fn recheck_grants(gate: &mut Gate, times: Times) -> Vec<Refusal> {
    let mut report = TickReport::default();
    let mut pass = Pass { times, budget: usize::MAX, used: 0, core_jobs: CORE_JOBS, report: &mut report, stop_after: None, stopped: false, door: None };
    waits::recheck_grants(gate, &mut pass);
    report.refused
}

opened! {
pub fn run_steps(gate: &mut Gate, times: Times, budget: TickBudget, core_jobs: &[CoreJob], stop_after: Option<&'static [u8]>) -> TickReport {
    let mut report = TickReport::default();
    // Vault's end row first (VA4): a vault that is deleted, gone or erased, or whose end row does not
    // read, runs no step of ordinary background work; the report says why. While an end waits or
    // is held the vault still serves, so the end's own due row fires.
    if let Err(r) = gate.serves() {
        report.refused.push(r);
        return report;
    }
    if gate.authority_snapshot().is_some() {
        gate.recheck_authority(times.authority);
    }
    // A copy the tick's own work reads and hashes good (the mover's read back, a merge) is marked at its moment.
    gate.store.reads_at(times.recording);
    let before_seq = gate.seq();
    let observing: Vec<_> = gate
        .ports
        .outside
        .values()
        .filter(|p| p.observes_vault())
        .cloned()
        .collect();
    if !observing.is_empty() {
        let read = gate.read_state(times);
        for port in &observing {
            port.on_tick(&read);
        }
        for port in &observing {
            port.reconcile_tick(gate);
        }
    }
    let mut pass = Pass { times, budget: budget.max_steps, used: 0, core_jobs, report: &mut report, stop_after, stopped: false, door: None };
    // The encryption switch: once after an open and once after this copy joined by receiving, every act parked for
    // the policy is owed its next run (`gate.inner_decided`, drained below). A change of the policy's row owes it in
    // its own commit (`commit/hook.rs`); nothing here looks again until one of the two happens.
    if std::mem::take(&mut gate.parked_seals_owed) {
        let owed = crate::call::wake_parked(&gate.store.snapshot(), Batch::new());
        if !owed.is_empty() {
            let woken = CoreCommit::new(gate, crate::kinds::WORK_INNER_DECIDED, b"acts parked for the encryption policy").batch(owed);
            match land(gate, woken, pass.times) {
                Ok(done) => pass.landed(done),
                Err(r) => {
                    gate.parked_seals_owed = true;
                    pass.refuse(r);
                }
            }
        }
    }
    // Secret's pending deposits are settled first (card T27): no row is written and no step is spent.
    if let Err(r) = deposits::sweep(gate) {
        pass.refuse(r);
    }
    for (at, step) in STEPS.iter().enumerate() {
        let began = std::time::Instant::now();
        (step.run)(gate, &mut pass);
        STEP_TIMES[at].fetch_add(began.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
        if pass.stopped {
            break;
        }
        // From the markers on, a line waiting at the door stops the tick's background work (`Gate::yield_to_door`):
        // the markers themselves always run whole, as a read right after a write may depend on them.
        if step.name == "markers" {
            pass.door = gate.door_waiting.clone();
        }
        if pass.door_waits() {
            pass.report.more = true;
            break;
        }
        // Asked again after each step: a step that lands the vault's end is the last one of this tick.
        if let Err(r) = gate.serves() {
            pass.refuse(r);
            break;
        }
    }
    if gate.seq() != before_seq {
        gate.notify_observing_ports(times);
    }
    for port in &observing {
        port.reconcile_tick(gate);
    }
    if let Some(due) = gate.group_commit_due_at() {
        report.next_wake = Some(report.next_wake.map_or(due, |prev| prev.min(due)));
    }
    report
}
}

/// What every step of one tick shares: the two clocks, what is left of the budget, the report.
pub(crate) struct Pass<'a> {
    pub times: Times,
    budget: usize,
    used: usize,
    pub core_jobs: &'a [CoreJob],
    pub report: &'a mut TickReport,
    /// The firing's commit after which the process dies (tests only; `None` in `Gate::tick`).
    stop_after: Option<&'static [u8]>,
    /// Set when it died: no later step runs.
    pub stopped: bool,
    /// The door's flag (`Gate::yield_to_door`), once the markers have run: raised, no further piece is taken.
    door: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl Pass<'_> {
    /// True, and the tick stops, when the process is to die after the firing's commit `step`.
    pub fn stops_after(&mut self, step: &[u8]) -> bool {
        if self.stop_after == Some(step) {
            self.stopped = true;
        }
        self.stopped
    }

    /// The moment every move of the tick is judged at. CHOICE of this module: the authority clock,
    /// as `Times` says for "a lifetime, a wait, a lease"; the recording clock only stamps rows.
    // TRIAL[gate-g7-tick-1]: Schedule's and Run's notes put due times and leases on the recording clock, `Times` puts a wait and a lease on the authority clock; built: the authority clock for every move, so `due` and `start` read one moment.
    pub fn now(&self) -> Moment {
        self.times.authority
    }

    /// True while at least one step of the budget remains and no door line waits.
    pub fn has_budget(&self) -> bool {
        self.used < self.budget && !self.door_waits()
    }

    /// Takes one step of the budget. False when it is used up: the tick says `more`.
    pub fn take(&mut self) -> bool {
        if self.used >= self.budget || self.door_waits() {
            self.report.more = true;
            return false;
        }
        self.used += 1;
        true
    }

    /// True while a line waits at the door and this tick yields to it.
    fn door_waits(&self) -> bool {
        self.door.as_ref().is_some_and(|door| door.load(std::sync::atomic::Ordering::SeqCst))
    }

    pub fn refuse(&mut self, refusal: Refusal) {
        self.report.refused.push(refusal);
    }

    pub fn landed(&mut self, done: CommitDone) {
        self.report.receipts.push(done.receipt);
    }

    pub fn receipt(&mut self, receipt: Receipt) {
        self.report.receipts.push(receipt);
    }

    pub fn drained(&mut self, n: usize) {
        self.report.drained += n;
    }
}

opened! {
/// One commit of the core's own work at `tick`: who acts (this machine, for the core), where, on
/// what basis, and what it writes.
pub struct CoreCommit {
    /// The act this commit is, when it has an id of its own (a firing's act): the commit then
    /// writes the key of that call (GA-3), so a firing after a crash finds it applied.
    pub call: Option<CallId>,
    pub verb: Name,
    /// What tells this commit apart from another of the same work ([`core_call`]): a marker's key, a
    /// due row's key and the step of its firing, a try's id. Never a count of commits.
    pub subject: Vec<u8>,
    pub place: Place,
    pub actor: Holder,
    pub under: Vec<Id>,
    pub origin: Origin,
    pub batch: Batch,
    pub arrived: Vec<Op>,
    pub acts: Vec<SignedAct>,
    pub clear: Vec<Marker>,
}
}

impl CoreCommit {
    /// The core's own work named `verb`, done by this machine, at the place of the whole vault.
    // TRIAL[gate-g7-tick-2]: the core's own upkeep has no place and `Origin` has no form for it; built: the log's place (`core_vault::log::log_place`, as Replica's copies do) and `Origin::Job` of the core named after the work.
    pub fn new(gate: &Gate, verb: Name, subject: &[u8]) -> CoreCommit {
        let work = Id::of(PURPOSE_TICK, &[verb.as_str().as_bytes(), subject]);
        CoreCommit {
            call: None,
            origin: Origin::Job { pack: core_pack::CORE, job: verb.clone(), work },
            verb,
            subject: subject.to_vec(),
            place: core_vault::log::log_place(),
            actor: Holder::machine(gate.machine),
            under: Vec::new(),
            batch: Batch::new(),
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
        }
    }

    pub fn batch(mut self, batch: Batch) -> CoreCommit {
        self.batch = self.batch.and(batch);
        self
    }

    pub fn clear(mut self, marker: Marker) -> CoreCommit {
        self.clear.push(marker);
        self
    }
}

/// The call id of a commit of the core's own work that is no act of its own: the work, its subject
/// and the moment on the commit's stamp. Card T21: nothing a reader may not see is in it. The
/// Store's commit number is not (two vaults that differ by a hidden write give one id), and a
/// marker's token is not either (the Store makes a token from its commit number). The subject is
/// what tells two commits of one kind of work apart: a marker's key, a due row's key and the step
/// of its firing, the id of a try, a hold, a Grant or a lend. Work with one subject for the whole
/// vault (the feed reader's cursor) is told apart by the moment, which the receipt's stamp shows
/// anyway; two commits of one work, subject and moment share the call, and their receipts are
/// told apart as the receipts of one call are (`commit::receipt`).
pub(crate) fn core_call(verb: &Name, subject: &[u8], recorded: Moment) -> CallId {
    CallId(Id::of(PURPOSE_TICK, &[b"commit", verb.as_str().as_bytes(), subject, &recorded.0.to_le_bytes()]))
}

opened! {
/// Applies one commit of the core's own work: its receipt is "applied" (GA-1: no change without
/// its receipt). The call id is [`core_call`]'s; a commit that is an act of its own (`c.call`)
/// keeps that act's id and writes the key of the call.
pub fn land(gate: &mut Gate, c: CoreCommit, times: Times) -> Result<CommitDone, Refusal> {
    let own = c.call;
    let call = own.unwrap_or_else(|| core_call(&c.verb, &c.subject, times.recording));
    let header = ActHeader {
        call,
        verb: c.verb,
        actor: c.actor,
        for_whom: c.actor,
        place: c.place,
        under: c.under,
        origin: c.origin,
        proved: None,
    };
    let plan = CommitPlan {
        header,
        end: ReceiptEnd::Applied,
        word: None,
        batch: c.batch,
        arrived: c.arrived,
        acts: c.acts,
        clear: c.clear,
        keep_answer: None,
    };
    match own {
        Some(call) => commit::commit_call_at(gate, plan, times, Id::of(PURPOSE_TICK, &[b"request", &call.0.to_stored()])),
        None => commit::commit_at(gate, plan, times),
    }
}
}

#[cfg(test)]
mod lease_pin_tests {
    use super::*;
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::types::Ports;
    use core_decls::setting::{ChangeSigner, Value};
    use core_rows::store::{Draft, View};
    use core_setting::{SettingPlace, pin_value_row_key, value_row_key};

    fn open_gate() -> Gate {
        let times = Times {
            recording: Moment(1000),
            authority: Moment(1000),
        };
        Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: core_secret::Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::NoRootYet,
            first_person: "Anne".into(),
            times,
        })
        .unwrap()
    }

    fn apply_batch(gate: &mut Gate, subject: &[u8], at: u64, batch: Batch) {
        let times = Times {
            recording: Moment(at),
            authority: Moment(at),
        };
        land(gate, CoreCommit::new(gate, VERB_TICK, subject).batch(batch), times).unwrap();
    }

    #[test]
    fn lease_ms_honors_pin_only_override_and_fails_closed_on_unreadable_pin() {
        let mut gate = open_gate();
        let machine_place = SettingPlace::Machine(gate.machine);
        let new_key = lease_key();
        let old_key = crate::tables::keys::TRY_LEASE_MS;

        assert_eq!(lease_ms(&gate).unwrap(), core_run::LEASE_MS_DEFAULT as u64);

        // 1. Pin-only run.lease_ms at Vault is returned.
        let batch = core_setting::pin_as(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &new_key,
            SettingPlace::Vault,
            Value::Int(45_000),
            ChangeSigner::Owner,
            None,
        )
        .unwrap();
        apply_batch(&mut gate, b"vault-pin", 1001, batch);
        let snap = gate.store.snapshot();
        assert!(snap.get(&value_row_key(&new_key, &SettingPlace::Vault)).is_none());
        assert!(snap.get(&pin_value_row_key(&new_key, &SettingPlace::Vault)).is_some());
        drop(snap);
        assert_eq!(lease_ms(&gate).unwrap(), 45_000);

        // 2. Pin-only run.lease_ms at Machine overrides Vault Pin and Vault Value.
        let batch = core_setting::pin_as(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &new_key,
            machine_place,
            Value::Int(30_000),
            ChangeSigner::Owner,
            None,
        )
        .unwrap();
        apply_batch(&mut gate, b"machine-pin", 1002, batch);
        assert_eq!(lease_ms(&gate).unwrap(), 30_000);

        let clear_vpin = core_setting::clear_pin_as(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &new_key,
            SettingPlace::Vault,
            ChangeSigner::Owner,
            None,
        )
        .unwrap();
        let set_vval = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &new_key,
            SettingPlace::Vault,
            Value::Int(55_000),
        )
        .unwrap();
        apply_batch(&mut gate, b"vault-val", 1003, clear_vpin.and(set_vval));
        assert_eq!(lease_ms(&gate).unwrap(), 30_000);

        // 3. Conflicting run.lease_ms and run.try_lease_ms involving a Pin returns SETTING_UNREADABLE.
        let conflict_pin = core_setting::pin_as(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &old_key,
            machine_place,
            Value::Int(25_000),
            ChangeSigner::Owner,
            None,
        )
        .unwrap();
        apply_batch(&mut gate, b"conflict-old-pin", 1004, conflict_pin);
        assert_eq!(lease_ms(&gate).unwrap_err().word, words::SETTING_UNREADABLE);

        let clear_old_pin = core_setting::clear_pin_as(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &old_key,
            machine_place,
            ChangeSigner::Owner,
            None,
        )
        .unwrap();
        let conflict_old_val = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &old_key,
            machine_place,
            Value::Int(25_000),
        )
        .unwrap();
        apply_batch(&mut gate, b"conflict-old-val", 1005, clear_old_pin.and(conflict_old_val));
        assert_eq!(lease_ms(&gate).unwrap_err().word, words::SETTING_UNREADABLE);

        // 4. Corrupt/unreadable Pin-only run.lease_ms at Vault returns SETTING_UNREADABLE.
        let mut vault_corrupt = open_gate();
        let draft = Draft::new(
            pin_value_row_key(&new_key, &SettingPlace::Vault),
            core_setting::KIND_VALUE,
            core_setting::store_place(&SettingPlace::Vault),
            b"corrupt-vault-pin".to_vec(),
        );
        apply_batch(&mut vault_corrupt, b"corrupt-vault", 1006, Batch::new().put(draft));
        assert_eq!(lease_ms(&vault_corrupt).unwrap_err().word, words::SETTING_UNREADABLE);

        // 5. Corrupt/unreadable Pin-only run.lease_ms at Machine returns SETTING_UNREADABLE.
        let mut machine_corrupt = open_gate();
        let m_place = SettingPlace::Machine(machine_corrupt.machine);
        let draft = Draft::new(
            pin_value_row_key(&new_key, &m_place),
            core_setting::KIND_VALUE,
            core_setting::store_place(&m_place),
            b"corrupt-machine-pin".to_vec(),
        );
        apply_batch(&mut machine_corrupt, b"corrupt-machine", 1007, Batch::new().put(draft));
        assert_eq!(lease_ms(&machine_corrupt).unwrap_err().word, words::SETTING_UNREADABLE);
    }
}
