//! Immutable task hand-in proofs and the exact-place cut over Program's scoped native state.
//! Stored `LANDING_ROW` bytes stay unchanged (`LandingSeen`); only a landing stamped with a
//! task's latest acceptance (or returned to `HandedIn` by a scan hit on it, or by a declared list that
//! is not answered) stands as `current`.

use crate::body::{ProgramBody, landing_key, landing_of_row, out};
use crate::forms::{AcceptedDelta, ExpectedState, Previous, Standing, TaskRef};
use crate::forms::{
    HandInCut, HandInCutArgs, HandInCutSeen, HandInProof, HandInSeen, LandSent, LandState,
    LandingSeen,
};
use crate::{HAND_IN_ROW, LANDING_ROW, REQUIRED_UNMET, SCAN_HIT, tasks, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, Stamp, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use forms_tasks::{ListQuery, ListSeen, Role, TaskReview, TaskSeen, TaskState};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const PURPOSE: Purpose = Purpose::new("program.hand_in_basis");

// Invalid UTF-8 prefix (`0xff`) keeps slot metadata disjoint from work-id keys in `LANDING_ROW`
// while staying readable under `LANDING_ROW`'s table rule (even when `HAND_IN_ROW` is narrowed).
const SLOT_META_KEY_PREFIX: &[u8] = b"\xffslot\0";
// First 5 bytes decode in postcard as a ~536 MB varint length, so `landing_of_row` rejects it.
const SLOT_META_MAGIC: [u8; 5] = [0xff, 0xff, 0xff, 0xff, 0x01];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SlotMeta {
    magic: [u8; 5],
    accepted: Option<Id>,
}

/// `LAND_SENT_ROW` payload: legacy `LandSent` prefix followed by the sent landing's exact
/// acceptance id (`None` when the landing carried no acceptance proof).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SentRecord {
    sent: LandSent,
    accepted: Option<Id>,
}

/// A verified open-try task claim carried into [`accept`].
pub(crate) struct AcceptedTask {
    pub task: Id,
    pub holder: Id,
    pub attempt: Id,
}

pub(crate) fn is_slot_meta_key(key: &[u8]) -> bool {
    key.starts_with(SLOT_META_KEY_PREFIX)
}

fn slot_meta_key(task: Id) -> RowKey {
    let mut key = Vec::with_capacity(SLOT_META_KEY_PREFIX.len() + 33);
    key.extend_from_slice(SLOT_META_KEY_PREFIX);
    key.extend_from_slice(&task.to_stored());
    RowKey::new(LANDING_ROW, key)
}

fn slot_meta(view: &dyn View, task: Id) -> Option<(Row, SlotMeta)> {
    let row = view.get(&slot_meta_key(task))?;
    let meta = row
        .read::<SlotMeta>()
        .filter(|meta| meta.magic == SLOT_META_MAGIC)?;
    Some((row, meta))
}

fn put_slot_meta(batch: Batch, place: Place, task: Id, accepted: Option<Id>) -> Batch {
    let meta = SlotMeta {
        magic: SLOT_META_MAGIC,
        accepted,
    };
    batch.put(Draft::of(slot_meta_key(task), LANDING_ROW, place, &meta))
}

pub(crate) fn sync_slot_meta(
    view: &dyn View,
    batch: Batch,
    place: Place,
    work: &str,
    accepted: Option<Id>,
) -> Batch {
    let Some(task) = ProgramBody::task_named(work) else {
        return batch;
    };
    if accepted.is_some()
        || slot_meta(view, task).is_some()
        || task_place(view, task) == Some(place)
    {
        return put_slot_meta(batch, place, task, accepted);
    }
    batch
}

pub(crate) fn sent_record(sent: LandSent, accepted: Option<Id>) -> SentRecord {
    SentRecord { sent, accepted }
}

pub(crate) fn read_sent_record(row: &Row) -> Option<(LandSent, Option<Id>)> {
    row.read::<SentRecord>()
        .map(|record| (record.sent, record.accepted))
        .or_else(|| row.read::<LandSent>().map(|sent| (sent, None)))
}

fn is_proof_of(key: &[u8], row: &Row, place: Place, task: Id) -> bool {
    row.place == place
        && postcard::from_bytes::<(Place, Id, [u8; 8], Id)>(key)
            .is_ok_and(|(key_place, key_task, _, _)| key_place == place && key_task == task)
}

fn has_visible_proof(view: &dyn View, place: Place, task: Id) -> bool {
    view.scan(&HAND_IN_ROW, &out(&(place, task)))
        .into_iter()
        .any(|(key, row)| is_proof_of(&key, &row, place, task))
}

fn proof_at_stamp(view: &dyn View, place: Place, task: Id, stamp: &Stamp) -> Option<Id> {
    view.scan(&HAND_IN_ROW, &out(&(place, task)))
        .into_iter()
        .find(|(key, row)| is_proof_of(key, row, place, task) && &row.stamp == stamp)
        .and_then(|(_, row)| row.read::<HandInProof>())
        .map(|proof| proof.id)
}

/// The acceptance of that id, whole: the task and the try a landing is of, and who held it.
pub(crate) fn accepted(view: &dyn View, place: Place, work: &str, id: Id) -> Option<HandInProof> {
    let task = ProgramBody::task_named(work)?;
    view.scan(&HAND_IN_ROW, &out(&(place, task)))
        .into_iter()
        .filter(|(key, row)| is_proof_of(key, row, place, task))
        .filter_map(|(_, row)| row.read::<HandInProof>())
        .find(|proof| proof.id == id)
}

pub(crate) fn slot_accepted(view: &dyn View, kept: &Row, work: &str) -> Option<Id> {
    let task = ProgramBody::task_named(work)?;
    if let Some((meta_row, meta)) = slot_meta(view, task) {
        if meta_row.stamp == kept.stamp {
            return meta.accepted;
        }
    }
    proof_at_stamp(view, kept.place, task, &kept.stamp)
}

fn is_task_slot(view: &dyn View, place: Place, work: &str, task: Id) -> bool {
    slot_meta(view, task).is_some()
        || view
            .get(&landing_key(work))
            .and_then(|row| landing_of_row(&row))
            .is_some_and(|kept| kept.attempt.is_some())
        || has_visible_proof(view, place, task)
}

// `tasks.get` includes descendants of the call place. Confirm the exact place against the
// task's entity in this reader's narrowed view, without asking for a list of tasks.
pub(crate) fn task_place_of(view: &dyn View, task: Id) -> Option<Place> {
    task_place(view, task)
}
pub(crate) fn is_task_slot_pub(view: &dyn View, place: Place, work: &str, task: Id) -> bool {
    is_task_slot(view, place, work, task)
}
fn task_place(view: &dyn View, task: Id) -> Option<Place> {
    view.get(&RowKey::by_id(TABLE_ENTITY, task))
        .filter(|row| row.kind == tasks::TASK)
        .map(|row| row.place)
}

fn not_here() -> Refusal {
    Refusal::new(
        words::CLAIM_UNREAD,
        "no such visible task at this exact place",
    )
}

// A work id still has one legacy landing slot. A plain write elsewhere must not replace
// a task's landing there, even when `tasks.get` hides that task from the writer, while
// plain work under a non-task Id remains allowed across places.
pub(crate) fn check_slot(view: &dyn View, place: Place, work: &str) -> Result<(), Refusal> {
    let Some(task) = ProgramBody::task_named(work) else {
        return Ok(());
    };
    let task_elsewhere = task_place(view, task).is_some_and(|here| here != place);
    let slot_elsewhere = slot_meta(view, task).is_some_and(|(row, _)| row.place != place);
    let legacy_task_elsewhere = view.get(&landing_key(work)).is_some_and(|row| {
        row.place != place && landing_of_row(&row).is_some_and(|kept| kept.attempt.is_some())
    });
    if task_elsewhere || slot_elsewhere || legacy_task_elsewhere {
        return Err(not_here());
    }
    Ok(())
}

fn proof_key(place: Place, task: Id, number: u64, act: Id) -> RowKey {
    RowKey::new(HAND_IN_ROW, out(&(place, task, number.to_be_bytes(), act)))
}

fn next_number(view: &dyn View, place: Place, task: Id) -> u64 {
    view.scan(&HAND_IN_ROW, &out(&(place, task)))
        .into_iter()
        .filter(|(_, row)| row.place == place)
        .filter_map(|(key, _)| {
            let (key_place, key_task, number, _): (Place, Id, [u8; 8], Id) =
                postcard::from_bytes(&key).ok()?;
            (key_place == place && key_task == task).then(|| u64::from_be_bytes(number))
        })
        .max()
        .unwrap_or(0)
        + 1
}

// Mirror `core_replica::stamp_from`: when overwriting an existing row at an equal clock
// moment, the Gate raises the commit stamp (and receipt.at) by one millisecond.
fn effective_at(view: &dyn View, cx_at: Moment, work: &str, task: Id) -> Moment {
    let past = |key: RowKey| {
        view.get(&key)
            .map(|row| Moment(row.stamp.when.0.saturating_add(1)))
    };
    [
        Some(cx_at),
        past(landing_key(work)),
        past(crate::reading::reading_key(work)),
        past(slot_meta_key(task)),
    ]
    .into_iter()
    .flatten()
    .max()
    .unwrap_or(cx_at)
}

/// THE PROOF of a task's hand-in that passed the claim: its acceptance, appended in the same batch
/// as the landing and the reading, and answered after the landing's own fields. Plain work keeps
/// its old positional answer and gets no acceptance.
pub(crate) fn accept(
    cx: &ActContext,
    view: &dyn View,
    claim: Option<AcceptedTask>,
    delta: Option<AcceptedDelta>,
    owners: bool,
    landing: LandingSeen,
    mut batch: Batch,
) -> Result<Answer, Refusal> {
    let output = if let Some(accepted) = claim {
        if task_place(view, accepted.task) != Some(cx.place) {
            return Err(not_here());
        }
        let proof = HandInProof {
            id: cx.act,
            at: effective_at(view, cx.at, &landing.work, accepted.task),
            work: landing.work.clone(),
            task: accepted.task,
            place: cx.place,
            repo: landing.repo.clone(),
            branch: landing.branch.clone(),
            head: landing.head.clone(),
            holder: accepted.holder,
            attempt: accepted.attempt,
        };
        // Use the same per-task ordinal for the immutable key and the reply.
        let number = match &delta {
            Some(accepted) => accepted.seq,
            None => next_number(view, cx.place, accepted.task),
        };
        let record = proof_key(cx.place, accepted.task, number, proof.id);
        batch = batch
            .expect(record.clone(), Expected::Absent)
            .put(Draft::of(record, HAND_IN_ROW, cx.place, &proof));
        batch = put_slot_meta(batch, cx.place, accepted.task, Some(proof.id));
        let mut output = out(&HandInSeen { landing, proof });
        if let Some(delta) = delta {
            output.extend(out(&delta));
        }
        output
    } else {
        // `tasks.get` also says "no such task" when the writer lacks read reach. An existing
        // task slot must not be overwritten as if the work were plain by a non-Owner, even
        // when the legacy landing row carries `attempt: None` (such as an Owner hand-in).
        if let Some(task) = ProgramBody::task_named(&landing.work) {
            if !owners && is_task_slot(view, cx.place, &landing.work, task) {
                return Err(Refusal::new(
                    words::NOT_THE_HOLDER,
                    format!(
                        "the task {} is held by another: only its holder hands it in; nothing was handed in",
                        landing.work
                    ),
                ));
            }
            batch = sync_slot_meta(view, batch, cx.place, &landing.work, None);
        }
        out(&landing)
    };
    Ok(Answer {
        batch,
        output,
        ..Answer::default()
    })
}

#[derive(Default)]
struct Basis {
    versions: BTreeMap<RowKey, Id>,
    stamps: BTreeSet<Id>,
    through: u64,
}

impl Basis {
    fn include(&mut self, key: RowKey, row: &Row) {
        self.versions.insert(key, row.version());
        self.stamps.insert(row.stamp.basis);
        self.through = self.through.max(row.stamp.when.0);
    }

    // The Gate binds the view to one vault. The stamp hashes the domain, exact place
    // (also when empty), canonical ordered RowKeys and full Row::version values.
    fn cut(&self, place: Place) -> HandInCut {
        HandInCut {
            stamp: Id::of(PURPOSE, &[&out(&place), &out(&self.versions)]),
            revision: self.stamps.len() as u64,
            through: self.through,
        }
    }
}

fn canonical_task(work: &str) -> Option<Id> {
    ProgramBody::task_named(work).filter(|id| id.to_hex() == work)
}

fn is_standing(
    accepted: Option<Id>,
    kept: &Row,
    landing: &LandingSeen,
    last_row: &Row,
    last: &HandInProof,
) -> bool {
    if landing.state != LandState::HandedIn || landing.commit.is_some() || accepted != Some(last.id)
    {
        return false;
    }
    if landing.work != last.work
        || landing.repo != last.repo
        || landing.branch != last.branch
        || landing.head != last.head
        || landing.handed_in_by != last_row.stamp.who
        || landing
            .attempt
            .is_some_and(|attempt| attempt != last.attempt || landing.handed_in_by != last.holder)
    {
        return false;
    }
    if kept.stamp == last_row.stamp {
        return true;
    }
    // A scan hit, or a declared list not answered yet, returns the landing to HandedIn without
    // creating a new acceptance; only the exact acceptance identity carried by the sent landing
    // can stand again.
    kept.stamp.when > last_row.stamp.when
        && landing
            .why
            .as_deref()
            .is_some_and(|why| why.starts_with(SCAN_HIT) || why.starts_with(REQUIRED_UNMET))
        && landing.receipt.is_some()
}

fn scan_proofs(
    view: &dyn View,
    place: Place,
    wanted: Option<Id>,
    basis: &mut Basis,
) -> Result<(Vec<HandInProof>, Option<(Row, u64)>), Refusal> {
    let mut history = Vec::new();
    let mut acts = BTreeSet::new();
    let mut last = None;
    for (key, row) in view.scan(&HAND_IN_ROW, &out(&place)) {
        if row.place != place {
            continue;
        }
        let (key_place, task, number, act): (Place, Id, [u8; 8], Id) =
            whole(&key).ok_or_else(not_here)?;
        if key_place != place || key != out(&(place, task, number, act)) || row.kind != HAND_IN_ROW
        {
            return Err(not_here());
        }
        if task_place(view, task) != Some(place) {
            continue;
        }
        let proof: HandInProof = whole(&row.body).ok_or_else(not_here)?;
        let seq = u64::from_be_bytes(number);
        if proof.id != act
            || !acts.insert(act)
            || proof.at != row.stamp.when
            || proof.place != place
            || proof.task != task
            || ProgramBody::task_named(&proof.work) != Some(task)
            || seq == 0
        {
            return Err(not_here());
        }
        basis.include(RowKey::new(HAND_IN_ROW, key), &row);
        if Some(task) == wanted {
            if seq != history.len() as u64 + 1 {
                return Err(not_here());
            }
            last = Some((row, seq));
            history.push(proof);
        }
    }
    Ok((history, last))
}

fn scan_landings(
    view: &dyn View,
    place: Place,
    wanted: Option<Id>,
    basis: &mut Basis,
) -> Result<Option<(Row, LandingSeen)>, Refusal> {
    let mut wanted_landing = None;
    for (key, row) in view.scan(&LANDING_ROW, b"") {
        if row.place != place {
            continue;
        }
        let Ok(work) = std::str::from_utf8(&key) else {
            continue;
        };
        let Some(task) = canonical_task(work) else {
            continue;
        };
        if task_place(view, task) != Some(place) {
            continue;
        }
        // Read exactly one published layout. A broken suffix isn't an
        // older landing without an attempt or without a commit.
        let landing = whole::<LandingSeen>(&row.body)
            .or_else(|| whole::<crate::forms::LandingAfter>(&row.body).map(Into::into))
            .or_else(|| whole::<crate::forms::LandingReceipt>(&row.body).map(Into::into))
            .or_else(|| whole::<crate::forms::LandingBefore>(&row.body).map(Into::into))
            .ok_or_else(not_here)?;
        if row.kind != LANDING_ROW || ProgramBody::task_named(&landing.work) != Some(task) {
            return Err(not_here());
        }
        if Some(task) == wanted {
            wanted_landing = Some((row, landing));
        } else {
            basis.include(RowKey::new(LANDING_ROW, key), &row);
        }
    }
    Ok(wanted_landing)
}

/// `program.hand_in_cut`: the cut of the exact place; with a work id, also that visible canonical
/// task's acceptances here in order and the one that stands now, both empty when it has none here,
/// is not a visible canonical task at this exact place, or is plain work.
pub(crate) fn read(view: &dyn View, place: Place, args: HandInCutArgs) -> Result<Answer, Refusal> {
    let (reply, _, _) = snapshot(view, place, args.work.as_deref())?;
    Ok(Answer {
        output: out(&reply),
        ..Answer::default()
    })
}

fn snapshot(
    view: &dyn View,
    place: Place,
    work: Option<&str>,
) -> Result<(HandInCutSeen, Standing, u64), Refusal> {
    let wanted = work
        .and_then(canonical_task)
        .filter(|task| task_place(view, *task) == Some(place));
    let mut basis = Basis::default();
    let (history, last_row) = scan_proofs(view, place, wanted, &mut basis)?;
    let slot = scan_landings(view, place, wanted, &mut basis)?;
    // P counts distinct acts, not rows. A replacement retains every proof
    // and every other slot; the new slot and proof share one new act. The
    // old slot still belongs to the *predecessor*, including its frontier.
    let next_revision = basis.stamps.len() as u64 + 1;
    let mut current = None;
    let mut seq = None;
    if let Some((kept, landing)) = slot {
        basis.include(landing_key(&landing.work), &kept);
        // The slot's acceptance marker is written in the same batch. A
        // damaged marker must not fall back to an older proof or to None.
        let task = wanted.ok_or_else(not_here)?;
        let accepted = if let Some(row) = view.get(&slot_meta_key(task)) {
            let meta: SlotMeta = whole(&row.body).ok_or_else(not_here)?;
            if row.kind != LANDING_ROW
                || row.place != place
                || row.stamp != kept.stamp
                || meta.magic != SLOT_META_MAGIC
            {
                return Err(not_here());
            }
            meta.accepted
        } else {
            // Before slot markers, only a proof stamped with the slot counted.
            proof_at_stamp(view, place, task, &kept.stamp)
        };
        if let (Some((row, number)), Some(last)) = (last_row, history.last())
            && is_standing(accepted, &kept, &landing, &row, last)
        {
            current = Some(last.clone());
            seq = Some(number);
        } else if landing.state == LandState::HandedIn
            && (landing.attempt.is_some() || accepted.is_some())
        {
            // There should be a matching proof. Missing or incoherent is not absent.
            return Err(not_here());
        }
    } else if !history.is_empty() {
        return Err(not_here());
    }
    Ok((
        HandInCutSeen {
            cut: basis.cut(place),
            history: work.is_some().then_some(history),
            current,
        },
        Standing { seq },
        next_revision,
    ))
}

fn whole<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Some(value),
        _ => None,
    }
}

fn moved() -> Refusal {
    Refusal::new(
        words::MOVED_SINCE_READ,
        "cannot establish the same task and hand-in cut",
    )
}

pub(crate) fn cut_request(view: &dyn View, place: Place, raw: &[u8]) -> Result<Answer, Refusal> {
    match postcard::take_from_bytes::<HandInCutArgs>(raw) {
        Ok((args, [] | [0])) => read(view, place, args),
        Ok((args, [1])) => {
            if let Some(work) = &args.work
                && canonical_task(work).and_then(|id| task_place(view, id)) != Some(place)
            {
                return Err(not_here());
            }
            let (reply, standing, _) = snapshot(view, place, args.work.as_deref())?;
            Ok(Answer {
                output: out(&(reply, standing)),
                ..Answer::default()
            })
        }
        _ => Err(Refusal::new(words::INPUT_UNREADABLE, "invalid cut request")),
    }
}

fn peer<T: serde::de::DeserializeOwned>(
    core: &dyn CoreCalls,
    verb: core_pack_api::base::register::Name,
    args: Vec<u8>,
) -> Result<T, Refusal> {
    let frame = ActInput {
        args,
        ..ActInput::default()
    };
    match core.call_verb(&verb, &frame.encode()) {
        InnerCall::Done(bytes) => whole(&bytes).ok_or_else(moved),
        _ => Err(moved()),
    }
}

/// No plain-work or Owner fallback on this path. Both peer reads are made
/// in the changing Gate act. The actual open try supplies the proof fields.
pub(crate) fn compare(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    work: &str,
    expected: ExpectedState,
) -> Result<(AcceptedTask, AcceptedDelta), Refusal> {
    let task = canonical_task(work).ok_or_else(moved)?;
    if task_place(view, task) != Some(cx.place) {
        return Err(moved());
    }
    check_slot(view, cx.place, work).map_err(|_| moved())?;
    let (seen, _, revision) = snapshot(view, cx.place, Some(work)).map_err(|_| moved())?;
    // A restored or independently updated landing can be the only row
    // retaining its commit stamp. Overwriting it would exchange one stamp
    // for another, not advance P. Never promise a delta in that case.
    if seen.cut != expected.program || revision <= seen.cut.revision {
        return Err(moved());
    }
    // The reply must be an empty, complete page with a cut, not the prefix
    // of an ordinary list.
    let query = ListQuery {
        stamp_only: true,
        ..ListQuery::default()
    };
    let page: ListSeen = peer(core, tasks::LIST, out(&query))?;
    let the_cut_alone = ListSeen {
        cut: Some(expected.tasks),
        ..ListSeen::default()
    };
    if page != the_cut_alone {
        return Err(moved());
    }
    // A live ordinary task has no result, no Ask and no done_at.
    // Of one that names a reviewer the answer goes on with its review, which is read too: the reply is read whole.
    let (live, _): (TaskSeen, TaskReview) = peer(core, tasks::GET, out(&TaskRef { task }))?;
    if live.task != task
        || live.key != RowKey::by_id(TABLE_ENTITY, task)
        || live.result.is_some()
        || live.ask.is_some()
        || live.done_at.is_some()
        || live.fork.is_some()
        || live.watch
        || matches!(live.role, Role::Checkin | Role::Ask)
        || live.brief.is_none()
        || !matches!(live.state, TaskState::Taken | TaskState::Blocked)
        || live.holder != expected.holder
        || live.attempt != expected.attempt
        || live.holder != Some(cx.actor.id)
    {
        return Err(moved());
    }
    let attempt = live.attempt.ok_or_else(moved)?;
    let current = seen.current.filter(|proof| proof.attempt == attempt);
    if current.as_ref().map(|proof| proof.id) != expected.hand_in
        || current.is_some_and(|proof| proof.holder != cx.actor.id || proof.work != work)
    {
        return Err(moved());
    }
    Ok((
        AcceptedTask {
            task,
            holder: cx.actor.id,
            attempt,
        },
        AcceptedDelta {
            previous: Previous {
                tasks: expected.tasks,
                program: seen.cut,
            },
            revision,
            // The key's ordinal follows this task's verified prefix, not
            // another task's history, the Gate sequence, or the clock.
            seq: seen.history.ok_or_else(moved)?.len() as u64 + 1,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{
        HandInArgs, LandArgs, LandSent, LandingBefore, ProcessAnswer, RunArgs, Tree,
    };
    use crate::{LAND_SENT_ROW, PORT, verbs};
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::ScopeValue;
    use core_pack_api::rows::store::{BlobHash, ByteRange, Stamp, Want};
    use core_pack_api::{
        ActInput, BoundEnvelope, CompiledBody, CoreCalls, FarAnswer, InnerCall, OutcomeTold,
        OutsideOutcome, PortAnswer, PortCall, RequestKey, SettingsInForce,
    };
    use serde::Serialize;

    fn id(what: &str) -> Id {
        Id::of(Purpose::new("test.hand_in"), &[what.as_bytes()])
    }

    #[derive(Default)]
    struct Rows(BTreeMap<RowKey, Row>);

    impl View for Rows {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(key).cloned()
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            let rows = self.0.iter().filter(|(key, _)| key.table == *table);
            rows.filter(|(key, _)| key.key.starts_with(prefix))
                .map(|(key, row)| (key.key.clone(), row.clone()))
                .collect()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    impl Rows {
        fn commit(&mut self, batch: Batch, stamp: &Stamp) {
            for expected in batch.expects {
                let now = self.0.get(&expected.key).map(Row::version);
                let holds = match expected.is {
                    Expected::Absent => now.is_none(),
                    Expected::Present => now.is_some(),
                    Expected::Version(version) => now == Some(version),
                };
                assert!(holds, "the batch is stale at {:?}", expected.key);
            }
            for want in batch.wants {
                match want {
                    Want::Put(draft) => {
                        let (key, row) = draft.stamped(stamp);
                        self.0.insert(key, row);
                    }
                    Want::Delete(key) => {
                        self.0.remove(&key);
                    }
                    Want::Owe { .. } => {}
                }
            }
        }
    }

    struct Core(Vec<u8>);

    impl CoreCalls for Core {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            assert_eq!(verb, &tasks::GET);
            InnerCall::Done(self.0.clone())
        }
        fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            PortAnswer::Journalled(RequestKey {
                act: id("request"),
                number: 0,
            })
        }
        fn owners(&self) -> Result<Vec<Id>, Refusal> {
            Ok(Vec::new())
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!("no bytes are staged")
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!("no bytes are read")
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("no Memory move")
        }
    }

    struct Bench {
        rows: Rows,
        core: Core,
        place: Place,
        builder: Id,
        task: Id,
        acts: u64,
    }

    impl Bench {
        fn new() -> Bench {
            let (place, builder, task) =
                (Place::whole_world(id("world")), id("builder"), id("task"));
            let seen = TaskSeen {
                task,
                line: "the row".into(),
                role: Role::Task,
                state: TaskState::Taken,
                ready: true,
                parent: None,
                waits_on: Vec::new(),
                due: None,
                type_ref: None,
                owner: None,
                assignee: None,
                holder: Some(builder),
                attempt: Some(id("try")),
                partner: None,
                open_to_take: true,
                watch: false,
                blocked_on: Vec::new(),
                fork: None,
                brief: None,
                result: None,
                ask: None,
                key: RowKey::by_id(TABLE_ENTITY, task),
                done_at: None,
            };
            let taken = Stamp {
                who: builder,
                when: Moment(1),
                basis: id("take"),
                machine: id("machine"),
            };
            let mut rows = Rows::default();
            let entity = Row::new(tasks::TASK, place, taken, Vec::new());
            rows.0.insert(RowKey::by_id(TABLE_ENTITY, task), entity);
            Bench {
                rows,
                core: Core(out(&seen)),
                place,
                builder,
                task,
                acts: 0,
            }
        }

        fn act<T: Serialize>(&mut self, verb: Name, args: &T) -> (Id, Vec<u8>) {
            self.acts += 1;
            let (at, act) = (Moment(1_000 + self.acts), id(&format!("act {}", self.acts)));
            let actor = Holder::person(self.builder);
            let cx = ActContext {
                actor,
                for_whom: actor,
                place: self.place,
                settings: SettingsInForce::new(),
                at,
                act,
                scope: ScopeValue::nothing(self.builder, at),
            };
            let input = ActInput {
                args: out(args),
                ..ActInput::default()
            };
            let answer = ProgramBody
                .call(&verb, &cx, &self.rows, &input.encode(), &self.core)
                .unwrap();
            let stamp = Stamp {
                who: self.builder,
                when: at,
                basis: act,
                machine: id("machine"),
            };
            self.rows.commit(answer.batch, &stamp);
            (act, answer.output)
        }

        fn hand_in(&mut self, head: &str) -> HandInProof {
            let args = HandInArgs {
                work: self.task.to_hex(),
                repo: "/r".into(),
                branch: "row/a".into(),
                head: head.into(),
                route: None,
            };
            let (_, output) = self.act(verbs::HAND_IN, &args);
            postcard::from_bytes::<HandInSeen>(&output).unwrap().proof
        }

        fn passed_run(&mut self, head: &str) {
            let args = RunArgs {
                work: self.task.to_hex(),
                worktree: "/r".into(),
                command: "check".into(),
                expect: "green".into(),
                env: Vec::new(),
            };
            let (act, _) = self.act(verbs::RUN, &args);
            let tree = Some(Tree {
                commit: head.into(),
                changed: false,
            });
            let fence = Some("host.fence.linux_landlock_run".into());
            self.told(act, vec!["green".into()], tree, fence);
        }

        fn land(&mut self) -> Id {
            let args = LandArgs {
                work: self.task.to_hex(),
                target: "main".into(),
                remote: "origin".into(),
                private: String::new(),
            };
            self.act(verbs::LAND, &args).0
        }

        fn told(&mut self, act: Id, out: Vec<String>, tree: Option<Tree>, fence: Option<String>) {
            let ended = ProcessAnswer {
                exit: Some(0),
                millis: 1,
                out,
                err: Vec::new(),
                tree,
                fence,
                refused: None,
                admitted: None,
            };
            let body = serde_json::to_vec(&ended).unwrap();
            let answer = FarAnswer {
                status: 200,
                body,
                headers: Vec::new(),
            };
            let outcome = OutsideOutcome::Sent {
                answer: answer.encode(),
            };
            let told = OutcomeTold {
                act,
                request: 0,
                port: PORT,
                outcome,
            };
            self.act(verbs::OUTCOME, &told);
        }

        fn landing_said(&mut self, act: Id, line: &str) {
            self.told(act, vec![line.into()], None, None);
        }

        fn cut(&self, work: Option<String>) -> HandInCutSeen {
            let answer = read(&self.rows, self.place, HandInCutArgs { work }).unwrap();
            postcard::from_bytes(&answer.output).unwrap()
        }

        fn landing(&self) -> Row {
            self.rows.0[&landing_key(&self.task.to_hex())].clone()
        }
    }

    /// TEAM3-01 with the proof: an older in-flight landing ending after a replacement hand-in
    /// leaves the replacement, its standing proof, and the cut unchanged; `program.run` and its
    /// outcome never move the cut; a scan hit restores `current`; the replacement lands cleanly.
    #[test]
    fn a_landing_that_ends_after_its_replacement_leaves_the_replacement_and_the_cut() {
        let mut bench = Bench::new();
        let work = Some(bench.task.to_hex());
        let first = bench.hand_in("aaaa");
        assert_eq!(first.task, bench.task);
        assert_eq!(first.holder, bench.builder);
        assert_eq!(first.attempt, id("try"));
        let before_run = bench.cut(work.clone());
        bench.passed_run("aaaa");
        assert_eq!(
            bench.cut(work.clone()),
            before_run,
            "program.run and its outcome do not change the hand-in cut"
        );
        assert_eq!(bench.cut(work.clone()).current.as_ref(), Some(&first));

        // Start an older landing, replace with identical head/try, finish older while replacement
        // stands handed-in, then start replacement landing and finish another superseded landing.
        let older_standing = bench.land();
        let again = bench.hand_in("aaaa");
        assert_ne!(first.id, again.id);
        let while_standing = (bench.cut(work.clone()), bench.landing());
        bench.landing_said(
            older_standing,
            "LAND landed c0 | ran before the push: 0 hits",
        );
        assert_eq!((bench.cut(work.clone()), bench.landing()), while_standing);
        assert_eq!(bench.cut(work.clone()).current.as_ref(), Some(&again));

        let older = bench.land();
        let third = bench.hand_in("aaaa");
        let newer = bench.land();
        let while_landing = (bench.cut(work.clone()), bench.landing());
        bench.landing_said(older, "LAND landed c1 | ran before the push: 0 hits");
        assert_eq!((bench.cut(work.clone()), bench.landing()), while_landing);
        let sent = RowKey::new(LAND_SENT_ROW, older.to_stored().to_vec());
        let sent: LandSent = bench.rows.0[&sent].read().unwrap();
        assert_eq!(sent.landing.commit.as_deref(), Some("c1"));

        let hit = "LAND scan-hit the scan exited 1; nothing was pushed | a.rs:1";
        bench.landing_said(newer, hit);
        assert_eq!(bench.cut(work.clone()).current.as_ref(), Some(&third));
        let last = bench.land();
        bench.landing_said(last, "LAND landed c2 | ran before the push: 0 hits");
        let settled = bench.cut(work);
        assert_eq!(settled.cut, bench.cut(None).cut);
        assert_eq!(settled.history, Some(vec![first, again, third]));
        assert_eq!(settled.current, None);
        let kept: LandingSeen = bench.landing().read().unwrap();
        assert_eq!(
            (kept.state, kept.commit.as_deref()),
            (LandState::Landed, Some("c2"))
        );
    }

    #[test]
    fn legacy_pre_receipt_landing_enters_cut_without_becoming_proof() {
        let mut bench = Bench::new();
        let work = bench.task.to_hex();
        let empty = bench.cut(None).cut;
        let legacy = LandingBefore {
            work: work.clone(),
            repo: "/r".into(),
            branch: "row/old".into(),
            head: "deadbeef".into(),
            handed_in_by: bench.builder,
            state: LandState::HandedIn,
            reads: "handed-in".into(),
            target: None,
            remote: None,
            landed_by: None,
            machine: None,
            commit: None,
            scan: None,
            hits: Vec::new(),
            files: Vec::new(),
            why: None,
        };
        let stamp = Stamp {
            who: bench.builder,
            when: Moment(500),
            basis: id("legacy"),
            machine: id("machine"),
        };
        let row = Row::new(LANDING_ROW, bench.place, stamp, out(&legacy));
        bench.rows.0.insert(landing_key(&work), row);

        let stamp_only = bench.cut(None);
        let with_work = bench.cut(Some(work.clone()));
        assert_eq!(stamp_only.cut, with_work.cut);
        assert_ne!(with_work.cut.stamp, empty.stamp);
        assert_eq!(with_work.cut.revision, 1);
        assert_eq!(with_work.cut.through, 500);
        assert_eq!(with_work.history, Some(Vec::new()));
        assert_eq!(with_work.current, None);

        // Plain-work landing row does not enter the cut.
        let plain = LandingBefore {
            work: "plain".into(),
            ..legacy
        };
        let plain_row = Row::new(LANDING_ROW, bench.place, stamp, out(&plain));
        bench.rows.0.insert(landing_key("plain"), plain_row);
        assert_eq!(bench.cut(None).cut, with_work.cut);
    }
}
