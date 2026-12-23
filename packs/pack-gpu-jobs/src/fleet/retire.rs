//! A lane leaves a box only after its files were read back, whole, from that box's own archive.
//!
//! Three kinds of row, each with one writer, so two machines never write over each other: the
//! request (the act that asks), the progress of each box (this pack's pass, on the home machine)
//! and a box's word (that box alone). The pass moves one box one step: it allows a copy, the box
//! answers with a proof, the pass permits the removal of exactly the proved files, the box answers
//! with a receipt. [`Order::proved`] is the one way to a [`Permit`] and [`Permit::settled`] the one
//! way to its end: time, a lost answer or an unreadable row leads to neither.
//!
//! Nothing here is a lock. A step is a limit, never an order: the box asks [`WORK`] again before
//! every effect, and a step that anything has overtaken is no longer given. While a permit stands
//! no order starts in its lane on that box, and no permit is made while one is open there, so
//! neither side needs to hold the other. No step takes a machine down or lets a rented box go.

use super::super::body::{Call, answer, encode, part, parted, refuse};
use super::admission::Generation;
use super::disk;
use super::snapshot::{Disk, Mount, Snapshot, State};
use super::{HEAD, PENDING, WRONG_MACHINE, live, publish, read_authentic_pending, stored};
use crate::forms::{AttemptRow, OfferRow, PlacementRow, names};
use crate::{effects, fit, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::{JobDecl, LapseAfter, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape};
use core_pack_api::{Answer, Declaration, FormWalker, Undo, VerbDecl};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Records a request to retire the lane at the place of the call. It removes nothing.
pub const RETIRE: Name = Name::new("gpu.box.retire");
/// The exact requests inside the place of the call, each with what stands at every box it names.
pub const READ: Name = Name::new("gpu.box.retire.read");
/// What the calling box may do now. A box asks again before every effect.
pub const WORK: Name = Name::new("gpu.box.retire.work");
/// The calling box's word on the step it was given, at a place that holds the request's lane. The
/// next regular pass takes it.
pub const REPORT: Name = Name::new("gpu.box.retire.report");
/// The regular pass: every request that stands, and the mounts the Owner lets it take unasked.
pub const PASS: Name = Name::new("gpu.box.retire.pass");
/// The targeted pass: one request, at the tick after it was recorded.
pub const TARGETED: Name = Name::new("gpu.box.retire.targeted");

/// A request, keyed by its id. Written once.
pub const REQUEST: Name = Name::new("gpu.retire");
/// How far one box is with one request, keyed `<box>/<request>`. Written by the two passes.
pub const PROGRESS: Name = Name::new("gpu.retire_progress");
/// A box's last word on one request, keyed as its progress. Written by that box.
pub const WORD: Name = Name::new("gpu.retire_word");

/// How often the regular pass runs.
pub const EVERY: Name = Name::new("gpu.box.retire.every");
/// How long a request is kept for a box that can not answer it yet.
pub const KEEP_PENDING_MS: Name = Name::new("gpu.box.retire.keep_pending_ms");
/// RISKY. How long files must have stayed unchanged before the regular pass takes them.
pub const COLD_AFTER_MS: Name = Name::new("gpu.box.retire.cold_after_ms");
/// RISKY. A mount's id in hex to what may be done there, each on its own: `read` and `destroy` for
/// the lane's files, `archive` to write copies into an archive mount, `regular` to let the regular
/// pass take the mount unasked, `disabled` to let it do so while the box runs no work. Empty by
/// default.
pub const MAY: Name = Name::new("gpu.box.retire.may");

/// The role of a mount that takes copies. Its lane says whose files it may hold.
pub const ROLE_ARCHIVE: Name = Name::new("archive");
/// The role of a mount that holds a service's logs: the regular pass takes only the cold files of
/// it.
pub const ROLE_LOGS: Name = Name::new("logs");

const EVERY_DEFAULT: u64 = 60_000;
const DAY: i64 = 86_400_000;
const KEEP_PENDING: i64 = 14 * DAY;
const COLD_AFTER: i64 = 7 * DAY;
/// A box that gave a step up is asked again after this long, doubled each time it gives up, at most
/// a day.
const AGAIN_FIRST: u64 = 60_000;
/// The due row of a targeted pass stays on the machine that recorded the request. Where that is not
/// the home machine it never fires, and the regular pass there takes the request when it arrives.
const TARGETED_LAPSES: u64 = 60_000;

const ASK_FORM: Name = Name::new("gpu.form.retire_ask");
const ID_FORM: Name = Name::new("gpu.form.retire_id");
const PAGE_FORM: Name = Name::new("gpu.form.retire_page");
const SEEN_FORM: Name = Name::new("gpu.form.retire_seen");
const WORK_FORM: Name = Name::new("gpu.form.retire_work");
const WORD_FORM: Name = Name::new("gpu.form.retire_word");
const ABOUT_FORM: Name = Name::new("gpu.form.retire_about");

/// Why a box waits, why it gave a step up, and what a call here is refused with.
pub mod why {
    use core_pack_api::base::register::Name;
    /// No fresh snapshot of the box: it is down, or was never seen.
    pub const BOX_DOWN: Name = Name::new("gpu.retire.box_down");
    /// A mount the request is about is not mapped, or nothing is mounted there.
    pub const MOUNT_MISSING: Name = Name::new("gpu.retire.mount_missing");
    /// A mount did not answer, or can not be told from another.
    pub const MOUNT_UNKNOWN: Name = Name::new("gpu.retire.mount_unknown");
    /// The box maps no archive that may hold this lane's files.
    pub const NO_ARCHIVE: Name = Name::new("gpu.retire.no_archive");
    /// The archive is under its reserve.
    pub const ARCHIVE_LOW: Name = Name::new("gpu.retire.archive_low");
    pub const MAY_NOT_READ: Name = Name::new("gpu.retire.may_not_read");
    pub const MAY_NOT_ARCHIVE: Name = Name::new("gpu.retire.may_not_archive");
    pub const MAY_NOT_DESTROY: Name = Name::new("gpu.retire.may_not_destroy");
    /// The regular pass may not take the mount, or not while its box runs no work.
    pub const MAY_NOT_REGULAR: Name = Name::new("gpu.retire.may_not_regular");
    /// Work holds the lane at the box, or a process there has a file of it open to write to it.
    pub const LEASED: Name = Name::new("gpu.retire.leased");
    /// Something runs at the box and no row says in which lane, or the box can not say who has a
    /// file of the lane open.
    pub const WORK_UNKNOWN: Name = Name::new("gpu.retire.work_unknown");
    /// An order waits in the lane: it is not idle.
    pub const QUEUED: Name = Name::new("gpu.retire.queued");
    /// A file changed too lately for the regular pass.
    pub const WARM: Name = Name::new("gpu.retire.warm");
    /// The files, the box or a volume are not what they were when they were read.
    pub const CHANGED: Name = Name::new("gpu.retire.changed");
    /// The archive does not hold exactly the lane's files.
    pub const PARTIAL: Name = Name::new("gpu.retire.partial");
    /// Something lies there that is no plain file, or could not be read.
    pub const UNREADABLE: Name = Name::new("gpu.retire.unreadable");
    /// The step was no longer given when its effect was due.
    pub const WITHDRAWN: Name = Name::new("gpu.retire.withdrawn");
    /// The box was asked and did not answer.
    pub const UNANSWERED: Name = Name::new("gpu.retire.unanswered");
    /// No box maps the lane.
    pub const NO_BOX: Name = Name::new("gpu.retire.no_box");
    pub const NO_SUCH_REQUEST: Name = Name::new("gpu.retire.no_such_request");
    /// A word on a step that does not stand.
    pub const OLD_WORD: Name = Name::new("gpu.retire.old_word");
    pub const ALL: &[Name] = &[
        BOX_DOWN,
        MOUNT_MISSING,
        MOUNT_UNKNOWN,
        NO_ARCHIVE,
        ARCHIVE_LOW,
        MAY_NOT_READ,
        MAY_NOT_ARCHIVE,
        MAY_NOT_DESTROY,
        MAY_NOT_REGULAR,
        LEASED,
        WORK_UNKNOWN,
        QUEUED,
        WARM,
        CHANGED,
        PARTIAL,
        UNREADABLE,
        WITHDRAWN,
        UNANSWERED,
        NO_BOX,
        NO_SUCH_REQUEST,
        OLD_WORD,
    ];
}

/// The files of a request, and what their age must be.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Files {
    /// Every file: a person asked.
    All,
    /// Every file, and none may have changed after this moment: an idle lane.
    AllUnchangedSince(Moment),
    /// Only the files that have not changed after this moment; the others stay: a service's logs.
    UnchangedSince(Moment),
}

/// One box of a request, with the mounts of the lane its snapshot mapped when the request was made.
/// Empty: the box was named and not yet seen. Every mount named here must still be there.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub machine: Id,
    pub mounts: Vec<Id>,
}

/// What was asked, word for word: it never changes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub lane: Place,
    pub boxes: Vec<Target>,
    pub files: Files,
    pub by: Holder,
    pub asked_at: Moment,
    /// From this moment on nothing more is allowed for it.
    pub until: Moment,
}

/// The boxes to ask; none: every box whose snapshot maps the lane.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    pub boxes: Vec<Id>,
}

/// One mounted folder, as the snapshot maps it: another volume under the same mount is another
/// thing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Mapped {
    pub mount: Id,
    pub volume: Id,
    pub lane: Place,
}

/// What a box may copy. It allows no removal.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub request: Id,
    pub machine: Id,
    /// The box as its snapshot knew it: after a new boot the files are proved again.
    pub generation: Generation,
    pub sources: Vec<Mapped>,
    pub archive: Mapped,
    pub files: Files,
    pub until: Moment,
    /// How many steps this box gave up before this one.
    pub round: u32,
}

/// A file by its name: the mount and the path under it, in the system's own bytes.
pub type FileName = (Id, Vec<u8>);

/// A set of files as one value: two sets are equal exactly when every name, length and content is.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileSet {
    pub files: u64,
    pub bytes: u64,
    pub digest: Id,
}

/// What a box read after its last copy: both sides, each from its own disk.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    pub order: Id,
    pub generation: Generation,
    /// Mount and volume as they were read: the sources in the order's sequence, then the archive.
    pub volumes: Vec<(Id, Id)>,
    pub source: FileSet,
    pub archive: FileSet,
    /// The last change among the files.
    pub newest: Option<Moment>,
}

/// What a box may remove: exactly the files its archive was proved to hold.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Permit {
    order: Order,
    files: FileSet,
    at: Moment,
}

/// What a box removed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub permit: Id,
    pub removed: FileSet,
    /// When the box last found its permit in force, before its last removal.
    pub at: Moment,
}

/// A removal that was permitted and done.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Retired {
    permit: Permit,
    receipt: Receipt,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Archived(Proof),
    Removed(Receipt),
    /// The box stopped and does nothing more for this step (the id of its order or permit).
    Held {
        step: Id,
        why: Name,
    },
}

/// A box's word on the step it was given.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub request: Id,
    pub machine: Id,
    pub said: Said,
    /// The change the next regular request has to wait for: the newest of a lane that is still
    /// warm, the oldest among the logs that stayed.
    pub warm: Option<Moment>,
}

/// Where one box stands with one request.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The box may do nothing now, and why.
    Pending {
        why: Name,
        round: u32,
        not_before: Moment,
    },
    /// The box may copy the files and prove the copies.
    Archive(Order),
    /// The box may remove the proved files. It stands until the box says what it did.
    Remove(Permit),
    Retired(Retired),
    /// The request ended here and removed nothing; what it waited for last.
    Lapsed(Name),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub step: Step,
    pub since: Moment,
}

/// What a box may do now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Work {
    Archive(Order),
    Remove(Permit),
    /// The permit does not hold any more. The box undoes what it has not decided and says how it
    /// ended: only its word closes a permit.
    Stop(Permit),
}

/// Which requests to read: one, or a page of all of them, inside the place of the call.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub request: Option<Id>,
    pub offset: u32,
    pub limit: u32,
}

/// A request as it was made, and every box it names. A box with no progress was not looked at yet,
/// or its row does not read.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub id: Id,
    pub request: Request,
    pub boxes: Vec<(Id, Option<Progress>)>,
}

impl FileSet {
    pub fn of(files: &BTreeMap<FileName, (u64, BlobHash)>) -> FileSet {
        let framed: Vec<_> = files
            .iter()
            .map(|((mount, path), (len, content))| {
                (mount.to_stored(), path, len.to_be_bytes(), content.0)
            })
            .collect();
        let parts: Vec<&[u8]> = framed
            .iter()
            .flat_map(|(mount, path, len, content)| [&mount[..], &path[..], &len[..], &content[..]])
            .collect();
        FileSet {
            files: files.len() as u64,
            bytes: files.values().map(|(len, _)| len).sum(),
            digest: Id::of(purposes::RETIRE_FILES, &parts),
        }
    }
}

impl Order {
    pub fn id(&self) -> Id {
        Id::of(purposes::RETIRE_STEP, &[b"archive", &encode(self)])
    }

    /// The one way to a permit: the box read exactly this order's files on this order's volumes,
    /// and both sides hold the same.
    pub fn proved(self, proof: &Proof, at: Moment) -> Result<Permit, Name> {
        let volumes = self.sources.iter().chain([&self.archive]);
        let as_mapped = volumes
            .map(|m| (m.mount, m.volume))
            .eq(proof.volumes.iter().copied());
        if at >= self.until {
            return Err(why::UNANSWERED);
        }
        if proof.order != self.id() || proof.generation != self.generation || !as_mapped {
            return Err(why::CHANGED);
        }
        if proof.source != proof.archive {
            return Err(why::PARTIAL);
        }
        match self.files {
            Files::AllUnchangedSince(cold) | Files::UnchangedSince(cold)
                if proof.newest.is_some_and(|newest| newest > cold) =>
            {
                Err(why::WARM)
            }
            _ => Ok(Permit {
                order: self,
                files: proof.source,
                at,
            }),
        }
    }
}

impl Permit {
    pub fn id(&self) -> Id {
        Id::of(purposes::RETIRE_STEP, &[b"remove", &encode(self)])
    }
    pub fn order(&self) -> &Order {
        &self.order
    }
    pub fn files(&self) -> &FileSet {
        &self.files
    }

    /// The one way to its end: the box removed exactly the permitted files, while it was permitted.
    pub fn settled(&self, receipt: &Receipt) -> Option<Retired> {
        (receipt.permit == self.id()
            && receipt.removed == self.files
            && receipt.at < self.order.until)
            .then(|| Retired {
                permit: self.clone(),
                receipt: receipt.clone(),
            })
    }
}

impl Retired {
    pub fn permit(&self) -> &Permit {
        &self.permit
    }
    pub fn receipt(&self) -> &Receipt {
        &self.receipt
    }
}

impl Said {
    fn step(&self) -> Id {
        match self {
            Said::Archived(proof) => proof.order,
            Said::Removed(receipt) => receipt.permit,
            Said::Held { step, .. } => *step,
        }
    }
}

impl Step {
    /// Nothing changes here any more.
    pub fn is_closed(&self) -> bool {
        matches!(self, Step::Retired(_) | Step::Lapsed(_))
    }

    /// The id a box's word has to name.
    fn id(&self) -> Option<Id> {
        match self {
            Step::Archive(order) => Some(order.id()),
            Step::Remove(permit) => Some(permit.id()),
            _ => None,
        }
    }

    fn round(&self) -> u32 {
        match self {
            Step::Pending { round, .. } => *round,
            Step::Archive(order) => order.round,
            Step::Remove(permit) => permit.order.round,
            Step::Retired(_) | Step::Lapsed(_) => 0,
        }
    }

    /// The box gave this step up: it is asked again later, with another order.
    fn given_up(why: &Name, round: u32, now: Moment) -> Step {
        let wait = (AGAIN_FIRST << round.min(16)).min(DAY as u64);
        Step::Pending {
            why: why.clone(),
            round: round.saturating_add(1),
            not_before: Moment(now.0.saturating_add(wait)),
        }
    }
}

/// The next step of one box. The same facts give the same step, so a pass that runs twice changes
/// nothing. `planned`: the order the facts allow now, or why they allow none.
fn next(
    step: Step,
    planned: Result<Order, Name>,
    word: Option<&Said>,
    may_destroy: bool,
    now: Moment,
    until: Moment,
) -> Step {
    let round = step.round();
    let last = match &step {
        Step::Retired(_) | Step::Lapsed(_) => return step,
        // Only the box knows what it did with a permit: neither time nor a changed fact closes one.
        Step::Remove(permit) => {
            return match word {
                Some(Said::Removed(receipt)) => match permit.settled(receipt) {
                    Some(retired) => Step::Retired(retired),
                    None => step,
                },
                Some(Said::Held { step: about, why }) if *about == permit.id() => {
                    if now >= until {
                        Step::Lapsed(why.clone())
                    } else {
                        Step::given_up(why, round, now)
                    }
                }
                _ => step,
            };
        }
        Step::Pending { why, .. } => why.clone(),
        Step::Archive(_) => why::UNANSWERED,
    };
    if now >= until {
        return Step::Lapsed(last);
    }
    if matches!(&step, Step::Pending { not_before, .. } if now < *not_before) {
        return step;
    }
    let waits = |why| Step::Pending {
        why,
        round,
        not_before: Moment(0),
    };
    let order = match planned {
        Ok(order) => order,
        Err(why) => return waits(why),
    };
    let given_up = |why: &Name| match (order.files, why) {
        // A lane that is in use is no work left over: another regular request comes when it is
        // idle.
        (Files::AllUnchangedSince(_), why) if *why == why::WARM => Step::Lapsed(why.clone()),
        (_, why) => Step::given_up(why, round, now),
    };
    match word {
        Some(Said::Archived(proof)) if proof.order == order.id() => {
            match order.clone().proved(proof, now) {
                Ok(permit) if may_destroy => Step::Remove(permit),
                Ok(_) => waits(why::MAY_NOT_DESTROY),
                Err(why) => given_up(&why),
            }
        }
        Some(Said::Held { step, why }) if *step == order.id() => given_up(why),
        _ => Step::Archive(order),
    }
}

/// The work that may still use a lane's files, read once for a whole call. Each row lies where its
/// order lies.
#[derive(Default)]
struct Leases {
    open: Vec<(Id, Place)>,
    /// The mounts with a disk lease, by machine. A lease outlives its attempt until nothing of it is
    /// left there.
    promised: BTreeSet<(Id, Id)>,
    queued: Vec<Place>,
    known: BTreeMap<Id, Place>,
    /// A row did not read: it may be about any box and any lane.
    unreadable: bool,
}

impl Leases {
    fn read(c: &Call) -> Leases {
        let mut all = Leases::default();
        let mut attempted = BTreeSet::new();
        for (key, row) in c.view.scan(&kinds::ATTEMPT, &[]) {
            match row.read_in_form::<AttemptRow>() {
                Ok(attempt) => {
                    all.known.insert(attempt.key, row.place);
                    if attempt.end.is_none() {
                        all.open.push((attempt.machine, row.place));
                    }
                    attempted.insert(key);
                }
                Err(_) => all.unreadable = true,
            }
        }
        // A placement no attempt answers yet is work on its way to that box.
        for (key, row) in c.view.scan(&kinds::PLACEMENT, &[]) {
            if attempted.contains(&key) {
                continue;
            }
            match row.read_in_form::<PlacementRow>() {
                Ok(placed) => {
                    all.known.insert(placed.key, row.place);
                    all.open.push((placed.machine, row.place));
                }
                Err(_) => all.unreadable = true,
            }
        }
        for (_, row) in c.view.scan(&disk::LEASE, &[]) {
            match row.read_in_form::<disk::Leases>() {
                Ok(on_volume) => {
                    let leases = on_volume.leases.iter().map(|placed| &placed.lease);
                    all.promised.extend(leases.map(|at| (at.machine, at.place)));
                }
                Err(_) => all.unreadable = true,
            }
        }
        all.queued = c
            .view
            .scan(&kinds::OPEN, &[])
            .into_iter()
            .map(|(_, row)| row.place)
            .collect();
        all
    }

    /// Why the lane's files at the box, which lie on `sources`, may still be in use. What runs there
    /// and stands in no row can be anywhere, so it holds every lane of the box.
    fn hold(
        &self,
        head: &Snapshot,
        offer: Option<&OfferRow>,
        lane: &Place,
        sources: &[&Disk],
    ) -> Option<Name> {
        let machine = head.stamp.machine;
        let overlaps = |place: &Place| place.stricter(lane).is_some();
        let open = |(at, place): &(Id, Place)| *at == machine && overlaps(place);
        // The machine counts what it knows of; the vault what it has promised.
        let promised = |disk: &&Disk| {
            disk.mount.booked > 0 || self.promised.contains(&(machine, disk.mount.id))
        };
        let facts = offer.map(|offer| &offer.facts);
        let running = head.load.running.iter().map(|(key, _)| *key);
        let mut shown = running.chain(
            facts
                .into_iter()
                .flat_map(|facts| facts.running.iter().map(|run| run.key)),
        );
        let mut kept = facts.into_iter().flat_map(|facts| &facts.ended);
        if self.open.iter().any(open)
            || sources.iter().any(promised)
            || shown
                .clone()
                .any(|key| self.known.get(&key).is_some_and(overlaps))
        {
            return Some(why::LEASED);
        }
        (self.unreadable
            || shown.any(|key| !self.known.contains_key(&key))
            || kept.any(|key| !self.known.contains_key(key)))
        .then_some(why::WORK_UNKNOWN)
    }
}

fn may(c: &Call, mount: Id, what: &str) -> bool {
    c.setting(&MAY)
        .and_then(Value::as_map)
        .and_then(|map| map.get(&mount.to_hex()))
        .and_then(Value::as_list)
        .is_some_and(|list| list.iter().any(|v| v.as_text() == Some(what)))
}

fn may_destroy(c: &Call, order: &Order) -> bool {
    order.sources.iter().all(|s| may(c, s.mount, "destroy"))
}

/// A mount that holds this lane's files and no others. One that is shared with a wider place is not
/// the lane's to retire.
fn is_of(mount: &Mount, lane: &Place) -> bool {
    mount.role != ROLE_ARCHIVE && mount.lane.is_inside(lane)
}

fn mapped(mount: &Mount) -> Mapped {
    Mapped {
        mount: mount.id,
        volume: mount.volume,
        lane: mount.lane,
    }
}

/// The newest word the box gave of itself, published or not: an older one could hide a new boot.
fn newest(c: &Call, machine: Id) -> Option<Snapshot> {
    let head = live(c, machine).ok()?;
    let own = read_authentic_pending(c, machine).0;
    match (head, own) {
        (Some(head), Some(own)) if !own.stamp.follows(&head.stamp) => Some(head),
        (_, Some(own)) => Some(publish(c, own)),
        (head, None) => head,
    }
}

/// Every box that gave a word of itself, by its newest one. A published word that does not read is
/// an error: no box is left out in silence.
fn seen(c: &Call) -> Result<BTreeMap<Id, Snapshot>, Refusal> {
    let mut all = BTreeMap::new();
    for (_, row) in c.view.scan(&HEAD, &[]) {
        let head: Snapshot = super::decode(&row)?;
        all.insert(head.stamp.machine, head);
    }
    for (key, _) in c.view.scan(&PENDING, &[]) {
        let machine = Id::from_stored(&key);
        all.extend(machine.and_then(|machine| Some((machine, newest(c, machine)?))));
    }
    Ok(all)
}

/// The archive mount of the same box that may hold all these files, or why none may. The files
/// never leave the box, nor the place that holds their lane.
fn archive(c: &Call, head: &Snapshot, sources: &[&Disk]) -> Result<Mapped, Name> {
    let mut missing = why::NO_ARCHIVE;
    let mut found: Option<&Mount> = None;
    for disk in &head.places {
        let mount = &disk.mount;
        let holds = |source: &&Disk| source.mount.lane.is_inside(&mount.lane);
        if mount.role != ROLE_ARCHIVE || !sources.iter().all(holds) {
            continue;
        }
        match &disk.state {
            State::Known(_, true) => missing = why::ARCHIVE_LOW,
            State::Known(_, false) if !may(c, mount.id, "archive") => {
                missing = why::MAY_NOT_ARCHIVE;
            }
            State::Known(_, false) => {
                found = Some(found.map_or(mount, |f| if f.id < mount.id { f } else { mount }));
            }
            State::Timeout | State::Unsupported => missing = why::MOUNT_UNKNOWN,
        }
    }
    found.map(mapped).ok_or(missing)
}

/// The order these facts allow for one box, or the reason they allow none. `itself`: the box asks,
/// so it is up, whatever the age of its last published word.
fn plan(
    c: &Call,
    leases: &Leases,
    (id, request): (Id, &Request),
    target: &Target,
    round: u32,
    itself: bool,
) -> Result<Order, Name> {
    let machine = target.machine;
    let head = newest(c, machine)
        .filter(|head| head.stamp.machine == machine && head.stamp.at <= c.cx.at)
        .filter(|head| itself || !head.stale)
        .ok_or(why::BOX_DOWN)?;
    let asked = request.files == Files::All;
    let of_request =
        |mount: &Mount| is_of(mount, &request.lane) && (asked || target.mounts.contains(&mount.id));
    let mut sources: Vec<&Disk> = head
        .places
        .iter()
        .filter(|disk| of_request(&disk.mount))
        .collect();
    // The same mounts make the same order, however the box lists them.
    sources.sort_by_key(|disk| disk.mount.id);
    let there = |id: &Id| sources.iter().any(|disk| disk.mount.id == *id);
    if sources.is_empty() || !target.mounts.iter().all(there) {
        return Err(why::MOUNT_MISSING);
    }
    let ids: BTreeSet<Id> = head.places.iter().map(|disk| disk.mount.id).collect();
    let known = |disk: &&Disk| matches!(disk.state, State::Known(..));
    if ids.len() != head.places.len() || !sources.iter().all(known) {
        return Err(why::MOUNT_UNKNOWN);
    }
    let offer = c.offer(machine);
    let all_may = |what: &str| sources.iter().all(|disk| may(c, disk.mount.id, what));
    if !asked {
        let on = offer
            .as_ref()
            .is_some_and(|offer| offer.execution.as_str() == fit::EXECUTION_ON);
        if !all_may("regular") || !(on || all_may("disabled")) {
            return Err(why::MAY_NOT_REGULAR);
        }
    }
    if !all_may("read") {
        return Err(why::MAY_NOT_READ);
    }
    if let Some(why) = leases.hold(&head, offer.as_ref(), &request.lane, &sources) {
        return Err(why);
    }
    let waits = |place: &Place| place.stricter(&request.lane).is_some();
    if matches!(request.files, Files::AllUnchangedSince(_)) && leases.queued.iter().any(waits) {
        return Err(why::QUEUED);
    }
    Ok(Order {
        request: id,
        machine,
        generation: Generation::of(&head.stamp),
        archive: archive(c, &head, &sources)?,
        sources: sources.iter().map(|disk| mapped(&disk.mount)).collect(),
        files: request.files,
        until: request.until,
        round,
    })
}

fn beside(kind: Name, machine: Id, request: Id) -> RowKey {
    part(kind, machine, &request.to_stored())
}

/// A row that does not read allows nothing, so it is as good as none.
fn read_row<T: Serialize + serde::de::DeserializeOwned>(c: &Call, key: &RowKey) -> Option<T> {
    stored(c, key).ok().flatten()
}

fn draft<T: Serialize>(key: RowKey, place: Place, value: &T) -> Result<Draft, Refusal> {
    let kind = key.table.clone();
    Draft::in_form(key, kind, place, value)
        .map_err(|_| refuse(words::INPUT_UNREADABLE, "the row has no stored form"))
}

fn only_this_pack(c: &Call) -> Result<(), Refusal> {
    if !c.own || c.core.called_by_a_body() {
        return Err(refuse(
            WRONG_MACHINE,
            "only the pack's own pass moves a retirement on",
        ));
    }
    Ok(())
}

fn only_the_machine(c: &Call, machine: Id) -> Result<(), Refusal> {
    if c.cx.actor != Holder::machine(machine) || c.core.called_by_a_body() {
        return Err(refuse(
            WRONG_MACHINE,
            "only the box itself does this, directly",
        ));
    }
    Ok(())
}

pub(super) fn call(name: &Name, c: &Call) -> Option<Result<Answer, Refusal>> {
    match name {
        n if n == &RETIRE => Some(ask(c)),
        n if n == &READ => Some(read(c)),
        n if n == &WORK => Some(work(c)),
        n if n == &REPORT => Some(report(c)),
        n if n == &PASS => Some(pass(c, None)),
        n if n == &TARGETED => Some(targeted(c)),
        _ => None,
    }
}

/// The boxes are those that map the lane now. A box that maps it later is not part of this request.
fn ask(c: &Call) -> Result<Answer, Refusal> {
    let Ask { boxes } = c.args()?;
    let lane = c.cx.place;
    let mut maps: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for (machine, head) in seen(c)? {
        let of_lane = head.places.iter().filter(|d| is_of(&d.mount, &lane));
        maps.insert(machine, of_lane.map(|disk| disk.mount.id).collect());
    }
    let named: BTreeSet<Id> = boxes.into_iter().collect();
    let known = |id: &Id| maps.contains_key(id) || c.offer(*id).is_some();
    if !named.iter().all(known) {
        return Err(refuse(words::NO_SUCH_MACHINE, "a box nobody has seen"));
    }
    if named.is_empty() {
        maps.retain(|_, mounts| !mounts.is_empty());
    } else {
        maps.retain(|machine, _| named.contains(machine));
        for machine in named {
            maps.entry(machine).or_default();
        }
    }
    let boxes: Vec<Target> = maps
        .into_iter()
        .map(|(machine, mounts)| Target { machine, mounts })
        .collect();
    if boxes.is_empty() {
        return Err(refuse(why::NO_BOX, "no box maps this lane"));
    }
    let id = Id::of(purposes::RETIRE, &[c.cx.act.as_bytes()]);
    let key = RowKey::by_id(REQUEST, id);
    let keep = c.setting_int(&KEEP_PENDING_MS, KEEP_PENDING);
    let request = Request {
        lane,
        boxes,
        files: Files::All,
        by: c.cx.actor,
        asked_at: c.cx.at,
        until: Moment(c.cx.at.0.saturating_add(keep)),
    };
    let batch = c.put_as_read(Batch::new(), draft(key.clone(), lane, &request)?);
    Ok(Answer {
        batch,
        ..answer(&id)
    }
    .arming(TARGETED, key, c.cx.at))
}

/// A request of the regular pass lies at the vault's level, where that pass may write: the lane it
/// is about says who reads it, never the place of its row.
fn read(c: &Call) -> Result<Answer, Refusal> {
    let page: Page = c.args()?;
    let one = page.request.map(|id| id.to_stored().to_vec());
    let rows = c.view.scan(&REQUEST, &one.unwrap_or_default());
    let standing: Vec<Standing> = rows
        .into_iter()
        .filter_map(|(key, row)| {
            Some((Id::from_stored(&key)?, row.read_in_form::<Request>().ok()?))
        })
        .filter(|(_, request)| request.lane.is_inside(&c.cx.place))
        .skip(page.offset as usize)
        .take(page.limit as usize)
        .map(|(id, request)| {
            let at = |t: &Target| (t.machine, read_row(c, &beside(PROGRESS, t.machine, id)));
            let boxes = request.boxes.iter().map(at).collect();
            Standing { id, request, boxes }
        })
        .collect();
    Ok(answer(&standing))
}

/// What the box may do now, judged again from the rows as they stand at the box itself.
fn work(c: &Call) -> Result<Answer, Refusal> {
    let machine = c.cx.actor.id;
    only_the_machine(c, machine)?;
    let mut given = Vec::new();
    let mut leases = None;
    for (key, row) in c.view.scan(&PROGRESS, &part(PROGRESS, machine, &[]).key) {
        let id = parted(&key).and_then(|(_, rest)| Id::from_stored(rest));
        let (Some(id), Ok(progress)) = (id, row.read_in_form::<Progress>()) else {
            continue;
        };
        let order = match &progress.step {
            Step::Archive(order) => order,
            Step::Remove(permit) => &permit.order,
            _ => continue,
        };
        let Some(request) = read_row::<Request>(c, &RowKey::by_id(REQUEST, id)) else {
            continue;
        };
        let Some(target) = request.boxes.iter().find(|t| t.machine == machine) else {
            continue;
        };
        let leases = leases.get_or_insert_with(|| Leases::read(c));
        let now = plan(c, leases, (id, &request), target, order.round, true);
        let stands = c.cx.at < request.until && now.as_ref() == Ok(order);
        let destroy = may_destroy(c, order);
        match progress.step {
            Step::Archive(order) if stands => given.push(Work::Archive(order)),
            Step::Remove(permit) if stands && destroy => given.push(Work::Remove(permit)),
            Step::Remove(permit) => given.push(Work::Stop(permit)),
            _ => {}
        }
    }
    Ok(answer(&given))
}

fn report(c: &Call) -> Result<Answer, Refusal> {
    let word: Word = c.args()?;
    only_the_machine(c, word.machine)?;
    if let Said::Held { why, .. } = &word.said
        && !why::ALL.contains(why)
    {
        return Err(refuse(words::INPUT_UNREADABLE, "no reason of this pack"));
    }
    let progress = beside(PROGRESS, word.machine, word.request);
    let (Some(request), Some(standing)) = (
        read_row::<Request>(c, &RowKey::by_id(REQUEST, word.request)),
        read_row::<Progress>(c, &progress),
    ) else {
        return Err(refuse(
            why::NO_SUCH_REQUEST,
            "no retirement asks this of the box",
        ));
    };
    // A late or repeated word must not write over the answer to the step that stands.
    if standing.step.id() != Some(word.said.step()) {
        return Err(refuse(why::OLD_WORD, "this step does not stand any more"));
    }
    let key = beside(WORD, word.machine, word.request);
    let batch = c.put_as_read(Batch::new(), draft(key, request.lane, &word)?);
    Ok(Answer {
        batch,
        ..Answer::default()
    })
}

/// The due row names its request by the key of it.
fn targeted(c: &Call) -> Result<Answer, Refusal> {
    let about: RowKey = c.args()?;
    let Some(id) = Id::from_stored(&about.key) else {
        return Err(refuse(why::NO_SUCH_REQUEST, "this is no request's key"));
    };
    pass(c, Some(id))
}

/// Moves every box of the request, or of all requests, one step.
fn pass(c: &Call, only: Option<Id>) -> Result<Answer, Refusal> {
    only_this_pack(c)?;
    let (mut batch, mut leases) = (Batch::new(), None);
    // The last regular request of each mount: the next one waits for it.
    let mut swept: BTreeMap<(Id, Id), (Moment, Id)> = BTreeMap::new();
    let wanted = only.map_or(Vec::new(), |id| id.to_stored().to_vec());
    for (key, row) in c.view.scan(&REQUEST, &wanted) {
        let (Some(id), Ok(request)) = (Id::from_stored(&key), row.read_in_form::<Request>()) else {
            continue;
        };
        for target in &request.boxes {
            if request.files != Files::All {
                for mount in &target.mounts {
                    let last = swept.entry((target.machine, *mount));
                    let last = last.or_insert((request.asked_at, id));
                    *last = (request.asked_at, id).max(*last);
                }
            }
            let Some(progress) = moved(c, &mut leases, (id, &request), target) else {
                continue;
            };
            if matches!(progress.step, Step::Remove(_)) {
                batch = super::expect_slot_evidence(c, batch, target.machine);
            }
            let at = beside(PROGRESS, target.machine, id);
            batch = c.put_as_read(batch, draft(at, row.place, &progress)?);
        }
    }
    if only.is_none() {
        batch = sweep(c, leases, &swept, batch)?;
    }
    Ok(Answer {
        batch,
        ..Answer::default()
    })
}

/// Where one box of a request goes from where it stands. `None`: it stays there.
fn moved(
    c: &Call,
    leases: &mut Option<Leases>,
    (id, request): (Id, &Request),
    target: &Target,
) -> Option<Progress> {
    let before = match c.view.get(&beside(PROGRESS, target.machine, id)) {
        None => None,
        // What a row that does not read said is not known, so nothing is said over it.
        Some(row) => Some(row.read_in_form::<Progress>().ok()?.step),
    };
    if before.as_ref().is_some_and(Step::is_closed) {
        return None;
    }
    let step = before.clone().unwrap_or(Step::Pending {
        why: why::UNANSWERED,
        round: 0,
        not_before: Moment(0),
    });
    let leases = leases.get_or_insert_with(|| Leases::read(c));
    let planned = plan(c, leases, (id, request), target, step.round(), false);
    let destroy = planned.as_ref().is_ok_and(|order| may_destroy(c, order));
    let word: Option<Word> = read_row(c, &beside(WORD, target.machine, id));
    let said = word.as_ref().map(|word| &word.said);
    let after = next(step, planned, said, destroy, c.cx.at, request.until);
    (before.as_ref() != Some(&after)).then_some(Progress {
        step: after,
        since: c.cx.at,
    })
}

/// Makes a request for each mount the Owner lets the regular pass take, where the facts allow a
/// copy now. A mount has one such request at a time, and the next one comes when files there can be
/// cold.
fn sweep(
    c: &Call,
    mut leases: Option<Leases>,
    swept: &BTreeMap<(Id, Id), (Moment, Id)>,
    mut batch: Batch,
) -> Result<Batch, Refusal> {
    let cold_after = c.setting_int(&COLD_AFTER_MS, COLD_AFTER);
    let cold = Moment(c.cx.at.0.saturating_sub(cold_after));
    let due = |machine: Id, mount: Id| {
        swept.get(&(machine, mount)).is_none_or(|(asked_at, id)| {
            let word: Option<Word> = read_row(c, &beside(WORD, machine, *id));
            let warm = word.and_then(|word| word.warm).unwrap_or(*asked_at);
            let last: Option<Progress> = read_row(c, &beside(PROGRESS, machine, *id));
            last.is_some_and(|last| last.step.is_closed()) && warm <= cold
        })
    };
    for (_, row) in c.view.scan(&HEAD, &[]) {
        let Ok(head) = row.read_in_form::<Snapshot>() else {
            continue;
        };
        let machine = head.stamp.machine;
        for mount in head.places.iter().map(|disk| &disk.mount) {
            let taken = mount.role != ROLE_ARCHIVE && may(c, mount.id, "regular");
            if !taken || !due(machine, mount.id) {
                continue;
            }
            let files = if mount.role == ROLE_LOGS {
                Files::UnchangedSince(cold)
            } else {
                Files::AllUnchangedSince(cold)
            };
            let target = Target {
                machine,
                mounts: vec![mount.id],
            };
            let keep = c.setting_int(&KEEP_PENDING_MS, KEEP_PENDING);
            let request = Request {
                lane: mount.lane,
                boxes: vec![target.clone()],
                files,
                by: c.cx.actor,
                asked_at: c.cx.at,
                until: Moment(c.cx.at.0.saturating_add(keep)),
            };
            let named = [
                &c.cx.act.as_bytes()[..],
                &mount.id.to_stored(),
                &machine.to_stored(),
            ]
            .map(<[u8]>::to_vec);
            let parts: Vec<&[u8]> = named.iter().map(Vec::as_slice).collect();
            let id = Id::of(purposes::RETIRE, &parts);
            let leases = leases.get_or_insert_with(|| Leases::read(c));
            let Ok(order) = plan(c, leases, (id, &request), &target, 0, false) else {
                continue;
            };
            let progress = Progress {
                step: Step::Archive(order),
                since: c.cx.at,
            };
            let key = RowKey::by_id(REQUEST, id);
            batch = c.put_as_read(batch, c.draft(key, &request)?);
            let at = beside(PROGRESS, machine, id);
            batch = c.put_as_read(batch, c.draft(at, &progress)?);
        }
    }
    Ok(batch)
}

/// Whether files are being removed at this box where this work would run. It does not start there
/// before the box says how that ended: until then, however late it is, files may lie aside.
pub(crate) fn leaves(c: &Call, machine: Id, place: &Place) -> bool {
    let meets = |source: &Mapped| source.lane.stricter(place).is_some();
    let of_box = c.view.scan(&PROGRESS, &part(PROGRESS, machine, &[]).key);
    of_box
        .into_iter()
        .any(|(_, row)| match row.read_in_form::<Progress>() {
            Ok(Progress {
                step: Step::Remove(permit),
                ..
            }) => permit.order.sources.iter().any(meets),
            _ => false,
        })
}

pub(super) fn walk(w: &mut impl FormWalker) {
    w.form::<Ask>(ASK_FORM);
    w.form::<Id>(ID_FORM);
    w.form::<Page>(PAGE_FORM);
    w.form::<Vec<Standing>>(SEEN_FORM);
    w.form::<Vec<Work>>(WORK_FORM);
    w.form::<Word>(WORD_FORM);
    w.form::<RowKey>(ABOUT_FORM);
}

pub(super) fn declare(d: &mut Declaration) {
    let write = |name, input, output| {
        VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::ROWS],
        )
    };
    d.verbs.extend([
        write(RETIRE, ASK_FORM, ID_FORM),
        VerbDecl::read(READ, PAGE_FORM, SEEN_FORM),
        VerbDecl::read(WORK, names::NOTHING, WORK_FORM),
        write(REPORT, WORD_FORM, names::NOTHING),
        write(PASS, names::NOTHING, names::NOTHING),
        write(TARGETED, ABOUT_FORM, names::NOTHING),
    ]);
    let kinds = [REQUEST, PROGRESS, WORD];
    d.kinds
        .extend(kinds.map(|name| KindDecl::new(name.clone(), name, Shape::Table)));
    d.words.error_words.extend(why::ALL.iter().cloned());
    d.jobs.extend([
        JobDecl::new(PASS, When::Setting(EVERY))
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(PASS),
        JobDecl::new(TARGETED, When::PerArming)
            .at_its_subject()
            .on_the_home_machine()
            .may_be_taken_again()
            .lapse_after(LapseAfter::Fixed {
                ms: TARGETED_LAPSES,
            })
            .under_power(TARGETED),
    ]);
    d.grant_asked.powers.extend([PASS, TARGETED]);
    let key = |name, value: Value, rule| KeyDecl::new(name, value.clone(), value, rule);
    let cadence = Trigger::Every {
        period_ms: EVERY_DEFAULT,
        first: None,
    };
    let again = ChangeHook {
        jobs_armed_again: vec![PASS],
        waits_cleared: vec![],
    };
    d.keys.extend([
        key(EVERY, cadence.to_value(), CompareRule::NotComparable).on_change(again),
        key(
            KEEP_PENDING_MS,
            Value::Int(KEEP_PENDING),
            CompareRule::NotComparable,
        ),
        key(
            COLD_AFTER_MS,
            Value::Int(COLD_AFTER),
            CompareRule::LargerIsStricter,
        )
        .risky(),
        key(
            MAY,
            Value::Map(BTreeMap::new()),
            CompareRule::SubsetPerEntryIsStricter,
        )
        .risky(),
    ]);
}

#[cfg(test)]
mod tests {
    //! The law of the row: only a whole proof makes a permit, only a whole receipt ends one, and
    //! neither time nor a missing answer nor a changed fact is taken for either.
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::collection::vec;
    use proptest::prelude::*;

    const UNTIL: Moment = Moment(1_000_000_000);

    fn id(n: u8) -> Id {
        Id::of(Purpose::new("gpu.test_retire_law"), &[&[n]])
    }

    fn set(n: u8) -> FileSet {
        let file = |n: u8| ((id(0), vec![n]), (1, BlobHash::of(&[n])));
        FileSet::of(&(0..n).map(file).collect())
    }

    fn order(boot: u64, round: u32, files: Files) -> Order {
        let at = |n| Mapped {
            mount: id(n),
            volume: id(n + 10),
            lane: Place::whole_world(id(9)),
        };
        Order {
            request: id(1),
            machine: id(2),
            generation: Generation {
                membership: 1,
                boot,
            },
            sources: vec![at(3), at(4)],
            archive: at(5),
            files,
            until: UNTIL,
            round,
        }
    }

    fn proof(order: &Order) -> Proof {
        let at = order.sources.iter().chain([&order.archive]);
        Proof {
            order: order.id(),
            generation: order.generation,
            volumes: at.map(|at| (at.mount, at.volume)).collect(),
            source: set(3),
            archive: set(3),
            newest: Some(Moment(5)),
        }
    }

    #[derive(Clone, Debug)]
    enum Event {
        Passes(u64),
        Boots,
        Refused(bool),
        Destroy(bool),
        /// A proof of the order that stands, with one thing wrong; 0: nothing is.
        Proves(u8),
        /// The same for a receipt on the permit that stands.
        Removes(u8),
        /// The box gives up the step that stands, or another one.
        Holds(bool),
    }

    fn event() -> impl Strategy<Value = Event> {
        prop_oneof![
            (0u64..200_000).prop_map(Event::Passes),
            Just(Event::Passes(UNTIL.0 / 2)),
            Just(Event::Boots),
            any::<bool>().prop_map(Event::Refused),
            any::<bool>().prop_map(Event::Destroy),
            (0u8..7).prop_map(Event::Proves),
            (0u8..4).prop_map(Event::Removes),
            any::<bool>().prop_map(Event::Holds),
        ]
    }

    fn said(event: &Event, step: &Step) -> Option<Said> {
        match (event, step) {
            (Event::Proves(fault), Step::Archive(order)) => {
                let mut proof = proof(order);
                match fault {
                    0 => {}
                    1 => proof.archive = set(2),
                    2 => proof.source = set(4),
                    3 => proof.volumes[2].1 = id(77),
                    4 => proof.volumes.truncate(1),
                    5 => proof.generation.boot += 1,
                    _ => proof.order = id(78),
                }
                Some(Said::Archived(proof))
            }
            (Event::Removes(fault), Step::Remove(permit)) => {
                let permitted = Receipt {
                    permit: permit.id(),
                    removed: permit.files,
                    at: Moment(1),
                };
                Some(Said::Removed(match fault {
                    0 => permitted,
                    1 => Receipt {
                        removed: set(2),
                        ..permitted
                    },
                    2 => Receipt {
                        permit: id(79),
                        ..permitted
                    },
                    _ => Receipt {
                        at: UNTIL,
                        ..permitted
                    },
                }))
            }
            (Event::Holds(this), step) => Some(Said::Held {
                step: step.id().filter(|_| *this).unwrap_or(id(80)),
                why: why::CHANGED,
            }),
            _ => None,
        }
    }

    proptest! {
        #[test]
        fn only_a_proof_permits_and_only_a_receipt_retires(events in vec(event(), 1..60)) {
            let mut step = Step::Pending { why: why::UNANSWERED, round: 0, not_before: Moment(0) };
            let (mut now, mut boot, mut refused, mut destroy) = (Moment(1_000), 1, false, true);
            let mut word: Option<Said> = None;
            for event in events {
                match event {
                    Event::Passes(ms) => now = Moment(now.0 + ms),
                    Event::Boots => boot += 1,
                    Event::Refused(is) => refused = is,
                    Event::Destroy(is) => destroy = is,
                    _ => word = said(&event, &step).or(word),
                }
                let planned = |step: &Step| match refused {
                    true => Err(why::LEASED),
                    false => Ok(order(boot, step.round(), Files::All)),
                };
                let before = step.clone();
                step = next(before.clone(), planned(&before), word.as_ref(), destroy, now, UNTIL);
                let again = next(step.clone(), planned(&step), word.as_ref(), destroy, now, UNTIL);
                prop_assert_eq!(&again, &step, "a second pass changes nothing");
                if before.is_closed() {
                    prop_assert_eq!(&before, &step, "an end is an end");
                }
                match (&before, &step) {
                    (Step::Remove(permit), Step::Remove(still)) => prop_assert_eq!(permit, still),
                    (_, Step::Remove(permit)) => {
                        let Some(Said::Archived(proof)) = &word else {
                            return Err(TestCaseError::fail("a permit without a proof"));
                        };
                        prop_assert!(destroy && !refused && now < UNTIL);
                        prop_assert_eq!(proof.order, permit.order.id());
                        prop_assert_eq!(permit.order.generation.boot, boot);
                        let both = (proof.source, proof.archive);
                        prop_assert_eq!(both, (permit.files, permit.files));
                    }
                    (Step::Remove(permit), Step::Retired(retired)) => {
                        let Some(Said::Removed(receipt)) = &word else {
                            return Err(TestCaseError::fail("an end without a receipt"));
                        };
                        prop_assert_eq!(receipt, &retired.receipt);
                        let ended = (receipt.permit, receipt.removed);
                        prop_assert_eq!(ended, (permit.id(), permit.files));
                    }
                    (Step::Remove(permit), _) => {
                        let Some(Said::Held { step, .. }) = &word else {
                            return Err(TestCaseError::fail("a permit closed without the box"));
                        };
                        prop_assert_eq!(*step, permit.id());
                    }
                    (before, Step::Retired(_)) => prop_assert!(before.is_closed(), "{:?}", before),
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn a_warm_file_is_no_proof_for_the_regular_pass() {
        for files in [
            Files::AllUnchangedSince(Moment(4)),
            Files::UnchangedSince(Moment(4)),
        ] {
            let order = order(1, 0, files);
            let proof = proof(&order);
            assert_eq!(order.clone().proved(&proof, Moment(6)), Err(why::WARM));
            let cold = Proof {
                newest: Some(Moment(4)),
                ..proof
            };
            assert!(order.proved(&cold, Moment(6)).is_ok());
        }
    }

    #[test]
    fn a_set_tells_every_name_mount_length_and_content_apart() {
        let one = |mount: u8, name: &[u8], len: u64, content: &[u8]| {
            let file = ((id(mount), name.to_vec()), (len, BlobHash::of(content)));
            FileSet::of(&[file].into())
        };
        let base = one(1, b"a", 1, b"x");
        for other in [
            one(2, b"a", 1, b"x"),
            one(1, b"b", 1, b"x"),
            one(1, b"a", 2, b"x"),
            one(1, b"a", 1, b"y"),
            FileSet::of(&BTreeMap::new()),
        ] {
            assert_ne!(base, other);
        }
        assert_eq!(base, one(1, b"a", 1, b"x"));
    }
}
