// PORTED FROM crates/oneiron/src/schedule/arm.rs, crates/oneiron/src/schedule/tables.rs @ fc850abbb26
//! A due row and its entry in the due index always move in one batch (SC-1).
//!
//! Keys. `schedule.due`: the job's name, 0x00, the subject's stored id (none for a job about
//! nothing); a name holds no 0x00, so the split is exact, and the rows of one job are one prefix.
//! `schedule.due_index`: the due time as 8 bytes big-endian, then the row's key; so key order is
//! due order and "what is due" is a scan of the index from its start.

use crate::trigger::TriggerRules;
use crate::declaration::BackoffRules;
use core_decls::schedule::{Backoff, JobDecl, JobPlace};
use crate::civil::KnownZones;
use crate::trigger::{Trigger, zone_of};
use crate::{DUE_ROW_LIFE, KIND_DUE, KIND_DUE_INDEX, Move, State, TABLE_DUE, TABLE_DUE_INDEX, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Location, Moment, Place};
use core_rows::form;
use core_rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use serde::{Deserialize, Deserializer, Serialize};

/// The key of a due row: the job and what it is about (ARCH-0086 1.3, "Key: (job code, subject)").
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DueKey {
    pub job: Name,
    /// What the job is about: nothing for an upkeep job; a lease, an ask, a peer for a deadline.
    pub subject: Option<Id>,
}

impl DueKey {
    pub fn new(job: Name, subject: Option<Id>) -> DueKey {
        DueKey { job, subject }
    }

    /// The key's bytes in `schedule.due`.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = job_prefix(&self.job);
        if let Some(subject) = &self.subject {
            out.extend_from_slice(&subject.to_stored());
        }
        out
    }

    pub fn parse(bytes: &[u8]) -> Option<DueKey> {
        let split = bytes.iter().position(|b| *b == 0)?;
        let job = Name::parse(std::str::from_utf8(&bytes[..split]).ok()?).ok()?;
        let rest = &bytes[split + 1..];
        let subject = if rest.is_empty() { None } else { Some(Id::from_stored(rest)?) };
        Some(DueKey { job, subject })
    }

    pub fn row_key(&self) -> RowKey {
        RowKey::new(TABLE_DUE, self.bytes())
    }

    /// Its entry in the due index at `at`.
    pub fn index_key(&self, at: Moment) -> RowKey {
        let mut key = at.0.to_be_bytes().to_vec();
        key.extend_from_slice(&self.bytes());
        RowKey::new(TABLE_DUE_INDEX, key)
    }
}

/// The prefix of every row of one job in `schedule.due`.
pub(crate) fn job_prefix(job: &Name) -> Vec<u8> {
    let mut out = job.as_str().as_bytes().to_vec();
    out.push(0);
    out
}

/// Reads an entry's key in the due index back into its time and the row's key.
pub(crate) fn parse_index_key(bytes: &[u8]) -> Option<(Moment, DueKey)> {
    let (time, rest) = bytes.split_first_chunk::<8>()?;
    Some((Moment(u64::from_be_bytes(*time)), DueKey::parse(rest)?))
}

/// The armer of a row and the Grant it armed under; the Gate looks the power up again at each
/// firing (SC-7). `None` on a row: the core armed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmedBy {
    pub who: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<Id>,
    /// Need G22: armed by a person through `schedule.arm`, under the job's `ArmBy::Power`. Such an arming ends when
    /// the job no longer declares that a holder of a power arms it (a pack's upgrade made it the core's alone); a row
    /// the core armed under a person's Grant (SC-7) has it false and keeps the Grant's own check.
    #[serde(default, skip_serializing_if = "is_false")]
    pub by_arming_power: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The stored form of an optional run of bytes: absent when none, else one binary (`core_rows::form::bytes`).
mod stored {
    use super::*;
    #[derive(Serialize, Deserialize)]
    struct Binary(#[serde(with = "form::bytes")] Vec<u8>);

    pub(crate) mod some_bytes {
        use super::*;
        pub(crate) fn serialize<S: serde::Serializer>(bytes: &Option<Vec<u8>>, to: S) -> Result<S::Ok, S::Error> {
            bytes.clone().map(Binary).serialize(to)
        }
        pub(crate) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Vec<u8>>, D::Error> {
            Ok(Option::<Binary>::deserialize(from)?.map(|bytes| bytes.0))
        }
    }
}

/// A retry asked for by another notion (Replica's exchange, Memory's sweep): a one-time due row
/// with its reason and the count of tries of the work it retries (step 2, 4.2: "a retry is a due
/// row"; no private timer anywhere, DESIGN.md 4.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retry {
    /// Why the work is tried again (a word of the notion that asked).
    pub reason: Name,
    /// How many tries of the work have failed so far; the back-off counts from it.
    pub tries: u32,
}

/// What the Gate hands in about this copy of the vault (seam 11; step 3 1.13, RP-12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThisCopy {
    /// The storage id of this copy. A restored image lands under a new one (ARCH-0086 1.6,
    /// "Restore": "without this machine's old id").
    pub id: Id,
    /// Whether this copy has joined a live machine (Replica's answer).
    pub joined: bool,
}

/// What the Gate hands in to an arming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arming {
    /// The recording clock, read by the Gate inside the write.
    pub now: Moment,
    /// The place the Store keeps the row at, and, for a job declared at its subject, the place of what the job is
    /// about. Where the firing is judged is [`Arming::location_of`].
    // TRIAL[seam-T5]: a stored row still names a world (`core_rows::store::Row::place`), so a job of the vault's level is kept at the Gate's place of the vault's own rows.
    pub place: Place,
    /// The copy that arms the row ([`ThisCopy::id`]).
    pub this_copy: Id,
    /// The armer, when a person or a pack arms under its Grant; `None` for the core.
    pub armed_by: Option<ArmedBy>,
}

impl Arming {
    /// Where a firing of `job` armed by this arming is judged: the vault's own level for a job declared at the
    /// vault (no world, no sight of one), the arming's place for a job declared at its subject (card T5).
    // CHOICE[T5]: the declaration says the kind of place; the arming gives the subject's place; the due row keeps the `Location`.
    pub fn location_of(&self, job: &JobDecl) -> Location {
        match job.place {
            JobPlace::Vault => Location::Vault,
            JobPlace::Subject => Location::At(self.place),
        }
    }
}

/// One armed job, as stored: its fields by name in the stored form (`Draft::in_form`), read by [`DueRow::from_row`].
/// Every field a move needs is a copy taken at arming, so that firing reads no Setting and no declaration
/// (ARCH-0086 1.4). A field added later carries `serde(default, skip_serializing_if)`, so a row written before it reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueRow {
    pub(crate) job: Name,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) subject: Option<Id>,
    /// A copy of the trigger it was armed with.
    pub(crate) trigger: Trigger,
    /// A copy of the lapse window in force at arming; `None`: it never lapses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) lapse_after_ms: Option<u64>,
    pub(crate) backoff: Backoff,
    pub(crate) wakes_stopped_vault: bool,
    /// The occurrence the next run serves. A retry, a stop at the budget or a run now never moves
    /// it, so the trigger's grid never moves.
    pub(crate) next_due: Moment,
    /// While set, the due time in place of `next_due`: after a failure, or a stop at the budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) resume_at: Option<Moment>,
    /// "Ask for a run now": due from then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) requested_at: Option<Moment>,
    /// The start marker (step 3 1.12, the row "start").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) started_at: Option<Moment>,
    /// When its last run ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) finished_at: Option<Moment>,
    /// Failures in a row (SC-9).
    pub(crate) failures: u32,
    /// Where a run that stopped at its budget goes on from.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "stored::some_bytes")]
    pub(crate) cursor: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) armed_by: Option<ArmedBy>,
    /// The copy that armed it. TRIAL[schedule-3]: a row armed on another copy can only have come with an image (it never travels).
    pub(crate) armed_on: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) retry: Option<Retry>,
    /// The notice of a refused firing was owed once already (CHOICE C35); cleared by a firing that runs.
    pub(crate) refusal_noticed: bool,
    /// Where the firing is judged (card T5): [`Arming::location_of`] at arming, kept by every move.
    #[serde(default = "the_vault", skip_serializing_if = "is_the_vault")]
    pub(crate) location: Location,
    /// A copy of the power the job's run needs from its pack's own Grant (card T17); `None`: a job of the core.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) power: Option<Name>,
    /// A copy of the declaration's "paid": a run can make money leave, so the Gate holds the amount first (card T17).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) paid: bool,
    /// The row a body of the job's pack armed it for (need G81, [`crate::arm_about`]); `None`: armed by the core,
    /// or about no row. The firing is handed this key, and the arming ends when no row stands at it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) about: Option<RowKey>,
    /// Armed again with another due time while its run was in flight (need G81: a firing that arms its own job
    /// again): the end of that run keeps the row for the new due time, where a one-time row is else removed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) armed_again_in_flight: bool,
    /// For a job declared `runs_armers_program`: the row of the program pinned by its armer at
    /// arming time (a Memory record or skill entity written by the armer), kept by every move.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) program: Option<RowKey>,
}

fn the_vault() -> Location {
    Location::Vault
}
fn is_the_vault(location: &Location) -> bool {
    *location == Location::Vault
}

impl DueRow {
    pub(crate) fn armed(
        key: &DueKey,
        job: &JobDecl,
        trigger: Trigger,
        lapse_after_ms: Option<u64>,
        arming: &Arming,
        zones: &KnownZones,
    ) -> Result<DueRow, Refusal> {
        DUE_ROW_LIFE.go(State::Absent, Move::Arm, State::Armed)?;
        let never_fires = || Refusal::new(words::NEVER_FIRES, format!("the job {} has no due time", job.name));
        let zone = zone_of(&trigger, zones).map_err(|_| never_fires())?;
        let next_due = trigger.first_due(arming.now, zone).ok_or_else(never_fires)?;
        Ok(DueRow {
            job: key.job.clone(),
            subject: key.subject,
            trigger,
            lapse_after_ms,
            backoff: job.backoff,
            wakes_stopped_vault: job.wakes_stopped_vault,
            next_due,
            resume_at: None,
            requested_at: None,
            started_at: None,
            finished_at: None,
            failures: 0,
            cursor: None,
            armed_by: arming.armed_by,
            armed_on: arming.this_copy,
            retry: None,
            refusal_noticed: false,
            location: arming.location_of(job),
            power: job.power.clone(),
            paid: job.paid,
            about: None,
            armed_again_in_flight: false,
            program: None,
        })
    }

    /// Reads a due row from its stored row: the one reader of the form, for this crate and the crates that read
    /// a due row. `None`: the body is not the stored form of a due row.
    pub fn from_row(stored: &Row) -> Option<DueRow> {
        stored.read_in_form().ok()
    }

    /// The draft that stores it under `key` at `place`.
    pub(crate) fn draft(&self, key: &DueKey, place: Place) -> Draft {
        Draft::in_form(key.row_key(), KIND_DUE, place, self).expect("a due row is plain data: names, ids, numbers and bytes")
    }

    /// The row armed again with a new trigger or a new window, or `None` when nothing changes (or the new trigger has
    /// no due time, which its arming refused before).
    /// It keeps its key, its armer, its copy, its last finish and a run in flight: one due row,
    /// not two. A changed trigger is due at its first occurrence after the last run, so that a
    /// cadence changed while the vault was down still runs once (SC-2), whichever comes first.
    /// Under a start marker `next_due` is not moved (need TAG-N7): it is the occurrence the firing in flight
    /// serves, by which Run finds its work and a back-off fires it again; the new trigger gives the next due time
    /// when that firing ends ([`crate::finish`]). One firing per row and time; the one more is the firing's own arming
    /// of the moment it serves ([`crate::arm_about_by_its_own_firing`], need CHID-N3).
    /// TRIAL[schedule-5]: the design does not say where a job armed again counts from; built: from its last run.
    pub(crate) fn armed_again(&self, job: &JobDecl, trigger: Trigger, lapse_after_ms: Option<u64>, now: Moment, zones: &KnownZones) -> Option<DueRow> {
        let same = self.trigger == trigger
            && self.lapse_after_ms == lapse_after_ms
            && self.backoff == job.backoff
            && self.wakes_stopped_vault == job.wakes_stopped_vault
            && self.power == job.power
            && self.paid == job.paid;
        if same {
            return None;
        }
        let mut row = self.clone();
        row.lapse_after_ms = lapse_after_ms;
        row.backoff = job.backoff;
        row.wakes_stopped_vault = job.wakes_stopped_vault;
        row.power = job.power.clone();
        row.paid = job.paid;
        if self.trigger != trigger {
            let zone = zone_of(&trigger, zones).ok()?;
            let next_due = match self.finished_at {
                Some(last) => trigger.first_due_after_run(last, zone),
                None => trigger.first_due(now, zone),
            }?;
            row.trigger = trigger;
            if row.started_at.is_none() {
                row.next_due = next_due;
                row.failures = 0;
                row.resume_at = None;
            }
        }
        Some(row)
    }

    pub fn key(&self) -> DueKey {
        DueKey::new(self.job.clone(), self.subject)
    }

    /// When it is due: its occurrence, or a resumed run's time while one is owed, or a run asked
    /// for now when that is earlier. This is the time of its entry in the due index.
    pub fn due_at(&self) -> Moment {
        let due = self.resume_at.unwrap_or(self.next_due);
        self.requested_at.map_or(due, |requested| requested.min(due))
    }

    pub fn trigger(&self) -> &Trigger {
        &self.trigger
    }
    pub fn next_due(&self) -> Moment {
        self.next_due
    }
    pub fn started_at(&self) -> Option<Moment> {
        self.started_at
    }
    pub fn finished_at(&self) -> Option<Moment> {
        self.finished_at
    }
    pub fn failures(&self) -> u32 {
        self.failures
    }
    pub fn cursor(&self) -> Option<&[u8]> {
        self.cursor.as_deref()
    }
    pub fn armed_by(&self) -> Option<ArmedBy> {
        self.armed_by
    }
    pub fn program(&self) -> Option<&RowKey> {
        self.program.as_ref()
    }
    pub fn armed_on(&self) -> Id {
        self.armed_on
    }
    pub fn retry(&self) -> Option<&Retry> {
        self.retry.as_ref()
    }
    pub fn wakes_stopped_vault(&self) -> bool {
        self.wakes_stopped_vault
    }
    pub fn location(&self) -> Location {
        self.location
    }
    pub fn power(&self) -> Option<&Name> {
        self.power.as_ref()
    }
    pub fn about(&self) -> Option<&RowKey> {
        self.about.as_ref()
    }
    pub fn paid(&self) -> bool {
        self.paid
    }

    /// True when this row came with a restored image (it was armed on another copy).
    pub fn came_with_image(&self, copy: &ThisCopy) -> bool {
        self.armed_on != copy.id
    }

    /// SC-5: on a copy that has not joined, nothing that came with the image is started.
    pub fn may_start_on(&self, copy: &ThisCopy) -> bool {
        copy.joined || !self.came_with_image(copy)
    }

    /// True when the occurrence is later than its job allows. A run an owner asked for is never
    /// dropped as late.
    pub fn past_its_window(&self, now: Moment) -> bool {
        self.requested_at.is_none()
            && self.lapse_after_ms.is_some_and(|window| now.0.saturating_sub(self.due_at().0) > window)
    }

    /// The moment a move counts from: never earlier than a start or an end already written, so a
    /// clock set back makes nothing fire again (SC-8). The recording clock's own floor is the Gate's.
    // CHOICE[C55]: scheduled work never fires early, and setting the clock back never fires it again.
    pub(crate) fn floor(&self, now: Moment) -> Moment {
        now.max(self.started_at.unwrap_or_default()).max(self.finished_at.unwrap_or_default())
    }

    /// The occurrence after the one this row serves, once that one ran or was dropped at `now`:
    /// the same one while it is still ahead, else the grid's first after `now` (lifted from the
    /// engine's `next_occurrence`, `crates/oneiron/src/schedule/run.rs`). `None`: the series has ended. A wall time
    /// whose zone is not known here is refused, so it is never read as the end of its series.
    pub(crate) fn next_occurrence(&self, now: Moment, zones: &KnownZones) -> Result<Option<Moment>, Refusal> {
        let zone = zone_of(&self.trigger, zones)?;
        Ok(if self.next_due > now { Some(self.next_due) } else { self.trigger.next_after(self.next_due, now, zone) })
    }

    pub(crate) fn clear_occurrence(&mut self) {
        self.cursor = None;
        self.failures = 0;
        self.refusal_noticed = false;
        self.armed_again_in_flight = false;
    }

    /// The count the back-off doubles from: the tries of a retry, else the failures in a row.
    pub(crate) fn backoff_count(&self) -> u32 {
        self.retry.as_ref().map_or(self.failures, |retry| retry.tries)
    }

    /// One more failure: counted, and due later by the back-off (SC-9).
    pub(crate) fn failed_once(&mut self, floor: Moment) {
        self.started_at = None;
        self.requested_at = None;
        self.failures = self.failures.saturating_add(1);
        if let Some(retry) = &mut self.retry {
            retry.tries = retry.tries.saturating_add(1);
        }
        let wait = self.backoff.delay(self.backoff_count(), &self.trigger);
        self.resume_at = Some(Moment(floor.0.saturating_add(wait)));
    }

    /// The row after an owner's restore lands at `now`, or `None` when it stands as it is (SC-4):
    /// a repeating job is next due after now with its marker, failures and cursor cleared; a
    /// one-time deadline stands. A wall time whose zone is not known here is refused.
    pub(crate) fn rebased(&self, now: Moment, zones: &KnownZones) -> Result<Option<DueRow>, Refusal> {
        if self.trigger.is_once() {
            return Ok(None);
        }
        let Some(next_due) = self.next_occurrence(now, zones)? else { return Ok(None) };
        let clean = next_due == self.next_due
            && self.started_at.is_none()
            && self.resume_at.is_none()
            && self.requested_at.is_none()
            && self.cursor.is_none()
            && self.failures == 0;
        if clean {
            return Ok(None);
        }
        let mut row = self.clone();
        row.next_due = next_due;
        row.started_at = None;
        row.resume_at = None;
        row.requested_at = None;
        row.cursor = None;
        row.failures = 0;
        Ok(Some(row))
    }
}

/// The state of a due row at `now`, read from its times (step 3 1.12: "Its state is read from its
/// times").
pub fn state_of(row: Option<&DueRow>, now: Moment) -> State {
    match row {
        None => State::Absent,
        Some(row) if row.started_at.is_some() => State::Started,
        Some(row) if row.due_at() <= now => State::Due,
        Some(_) => State::Armed,
    }
}

/// A due row as read from a view, with the stored row it came from (its place and version).
pub(crate) struct Found {
    pub(crate) stored: Row,
    pub(crate) due: DueRow,
}

impl Found {
    pub(crate) fn read(stored: Row) -> Result<Found, Refusal> {
        let due = DueRow::from_row(&stored)
            .ok_or_else(|| Refusal::new(words::UNREADABLE_ROW, "a due row could not be read"))?;
        Ok(Found { stored, due })
    }

    pub(crate) fn go(&self, now: Moment, by: Move, to: State) -> Result<State, Refusal> {
        DUE_ROW_LIFE.go(state_of(Some(&self.due), now), by, to)
    }

    pub(crate) fn prior(&self) -> (Id, Moment) {
        (self.stored.version(), self.due.due_at())
    }

    /// Capture the version and index time before changing the row. The cursor can be large.
    pub(crate) fn update(
        mut self,
        key: &DueKey,
        now: Moment,
        by: Move,
        to: State,
        change: impl FnOnce(&mut DueRow),
    ) -> Result<Batch, Refusal> {
        self.go(now, by, to)?;
        let prior = self.prior();
        change(&mut self.due);
        Ok(write(Some(prior), key, Some(&self.due), self.stored.place))
    }

    pub(crate) fn remove(&self, key: &DueKey, now: Moment, by: Move) -> Result<Batch, Refusal> {
        self.go(now, by, State::Absent)?;
        Ok(write(Some(self.prior()), key, None, self.stored.place))
    }
}

pub(crate) fn find(view: &dyn View, key: &DueKey) -> Result<Option<Found>, Refusal> {
    view.get(&key.row_key()).map(Found::read).transpose()
}

pub(crate) fn find_armed(view: &dyn View, key: &DueKey) -> Result<Found, Refusal> {
    find(view, key)?.ok_or_else(|| Refusal::new(words::NOT_ARMED, format!("no due row for {}", key.job)))
}

/// An entry of the due index: its key is all it holds.
pub(crate) fn index_draft(key: RowKey, place: Place) -> Draft {
    Draft::new(key, KIND_DUE_INDEX, place, Vec::new())
}

/// The batch that writes `new` in place of `prior` under `key`, and moves its entry in the due
/// index with it: one batch, which the Gate applies whole (SC-1). It expects the prior row to be
/// exactly as read, so that two moves made from one moment cannot both land.
pub(crate) fn write(prior: Option<(Id, Moment)>, key: &DueKey, new: Option<&DueRow>, place: Place) -> Batch {
    let expected = prior.map_or(Expected::Absent, |(version, _)| Expected::Version(version));
    let mut batch = Batch::new().expect(key.row_key(), expected);
    let old_at = prior.map(|(_, at)| at);
    let new_at = new.map(DueRow::due_at);
    if let Some(at) = old_at && new_at != old_at {
        batch = batch.delete(key.index_key(at));
    }
    let Some(row) = new else { return batch.delete(key.row_key()) };
    batch = batch.put(row.draft(key, place));
    if let Some(at) = new_at && new_at != old_at {
        batch = batch.put(index_draft(key.index_key(at), place));
    }
    batch
}
