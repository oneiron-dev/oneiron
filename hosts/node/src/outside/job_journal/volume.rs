//! A job bound to one mapped volume.
//!
//! The journal judges the volume with the pack's own plan (`pack_gpu_jobs::fleet::disk`), on a map it has probed
//! under its lock, beside every lease it holds. Only then is the intent written, with the lease in the same image,
//! and only then does the manager hear of the job. The bytes are free again when the unit is closed AND its folder
//! is proved empty on the leased volume. A request without a [`Selection`] has the scalar of [`Facts::free_disk`],
//! as it always had.

use super::{Environment, Error, Facts, Job, Journal, Locked, Record, Request, State, UnitManager};
use core_base::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_secret::Signature;
use pack_gpu_jobs::fleet::Snapshot as Map;
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::disk::{Hold, Lease, On, Verdict, Why, lane_of, selected};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::{Path, PathBuf};

/// Signs a request with the selection behind it: neither is a start without the other.
pub const START_ON_VOLUME: Purpose = Purpose::new("host.job.start_on_volume");

/// The place that a placement leased for its job, the volume that place was, and for whom the disks were judged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub place: Id,
    pub volume: Id,
    /// The place of the job's order. `None`: a launch that does not say it, which is judged for the lane of the leased
    /// disk. That is no byte of the form, so what was signed before the place was carried is signed still.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lane_at_the_end"
    )]
    pub lane: Option<Place>,
}

/// The form is positional and has no word for "no more fields": a last field that does not read is absent.
fn lane_at_the_end<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Place>, D::Error> {
    Ok(Option::deserialize(from).unwrap_or(None))
}

impl Selection {
    /// What the requirements of a launch select. `None`: a launch that has the scalar alone.
    pub fn of(require: &[Name]) -> Option<Self> {
        let (place, volume) = selected(require)?;
        let lane = lane_of(require);
        Some(Self {
            place,
            volume,
            lane,
        })
    }

    fn is_held_by(&self, lease: &Lease) -> bool {
        self.place == lease.place && self.volume == lease.volume
    }
}

/// What a job holds of a volume, from before its launch until its folder there is proved empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeLease {
    pub lease: Lease,
    /// The one folder the payload is written to: that of the job's key, under the leased place as the map of
    /// `lease.generation` has it.
    pub root: PathBuf,
}

/// The host's own reading of its volumes. The journal asks under its lock and keeps no answer for the next question.
pub trait Volumes {
    /// Every mapped place, measured now; a map that is too old is told as stale. `booked` counts the keys that the
    /// map's load or its folders name, and no other. A host that has its scalar alone answers [`Error::NoAnswer`].
    fn probe(&self) -> Result<Map, Error>;
    /// The absolute folder that is `place` in the map just probed.
    fn root(&self, place: Id) -> Result<PathBuf, Error>;
    /// True only when `folder` was looked for on its mounted volume and is not there, or holds nothing.
    fn is_empty(&self, folder: &Path) -> Result<bool, Error>;
}

/// Why no lease stands on the map of now: a volume that is full, one that is not the leased one, or one that nobody
/// can vouch for.
fn refusal(verdict: Verdict) -> Error {
    match verdict {
        Verdict::NoAnswer(Why::Moved) => Error::Moved,
        Verdict::NoAnswer(_) => Error::NoAnswer,
        Verdict::NoRoom | Verdict::Fits => Error::Capacity,
    }
}

impl VolumeLease {
    /// `lease` with its folder, as the map just probed has it.
    fn rooted(lease: Lease, volumes: &dyn Volumes) -> Result<Self, Error> {
        let place = volumes.root(lease.place)?;
        if !place.is_absolute() {
            return Err(Error::Invalid);
        }
        let root = place.join(lease.key.to_hex());
        Ok(Self { lease, root })
    }
}

impl Journal {
    /// Starts a signed job on the volume that its placement leased. The same start again finds the job that stands,
    /// with its lease addressed in the map of now.
    pub fn start_on(
        &self,
        req: &Request,
        selection: &Selection,
        signature: &Signature,
        env: &dyn Environment,
        volumes: &dyn Volumes,
        manager: &dyn UnitManager,
    ) -> Result<Record, Error> {
        let mut locked = self.lock()?;
        let facts = locked.authorize_start(req, Some(selection), signature, env)?;
        if let Some(record) = locked.snapshot.record(req.key) {
            return match (record.state, record.volume) {
                (State::Closed, _) => Err(Error::Closed),
                (_, Some(held)) if selection.is_held_by(&held.lease) => {
                    locked.address(req.key, volumes)
                }
                _ => Err(Error::Conflict),
            };
        }
        locked.check_fit(req, facts, Some(selection))?;
        let lease = locked.lease(req, selection, volumes)?;
        locked.snapshot.volumes.insert(req.key, lease);
        locked.launch(req, manager)
    }

    /// How a job stands and where: its unit as [`Journal::status`] tells it, its lease addressed in the map of now.
    /// The lease is over once the unit is closed and its folder is proved empty on the leased volume.
    pub fn status_on(
        &self,
        key: Id,
        manager: &dyn UnitManager,
        volumes: &dyn Volumes,
    ) -> Result<Option<Record>, Error> {
        let mut locked = self.lock()?;
        let unit = locked.status(key, manager)?;
        if unit.as_ref().is_none_or(|record| record.volume.is_none()) {
            return Ok(unit);
        }
        let record = locked.address(key, volumes)?;
        if record.state == State::Closed
            && let Some(held) = &record.volume
            && volumes.is_empty(&held.root)?
        {
            locked.snapshot.volumes.remove(&key);
            locked.sync()?;
        }
        Ok(locked.snapshot.record(key))
    }
}

impl Locked<'_> {
    /// The map as it is now. One of another machine, one too old, or one from before a lease that stands here is no
    /// answer: after a restart nothing is addressed through what the machine was.
    fn probe(&self, volumes: &dyn Volumes) -> Result<Map, Error> {
        let map = volumes.probe()?;
        let held = self.snapshot.volumes.values();
        let newest = held.map(|held| held.lease.generation).max();
        let passed = newest > Some(Generation::of(&map.stamp));
        if map.stamp.machine != self.snapshot.machine.id() || map.stale || passed {
            return Err(Error::NoAnswer);
        }
        Ok(map)
    }

    /// Everything promised here: each lease on its volume and, on the scratch, every live job that has none.
    fn holds(&self) -> Vec<Hold> {
        let volumes = &self.snapshot.volumes;
        let by_scalar = |job: &&Job| job.live() && !volumes.contains_key(&job.request.key);
        let jobs = self.snapshot.jobs.values().filter(by_scalar);
        let on_scratch = jobs.map(|job| Hold {
            key: job.request.key,
            on: On::Scratch,
            bytes: job.request.disk_bytes,
        });
        let leased = volumes.values().map(|held| held.lease.hold());
        leased.chain(on_scratch).collect()
    }

    /// The lease of a job that is about to start, judged as its placement was: on the leased volume alone, and for the
    /// place of its order, whose scratch keeps its own reserve too. The leased disk may be of a wider lane, which has
    /// the scratches of others as well.
    fn lease(
        &self,
        req: &Request,
        selection: &Selection,
        volumes: &dyn Volumes,
    ) -> Result<VolumeLease, Error> {
        let map = self.probe(volumes)?;
        let mut mounts = map.places.iter().map(|disk| &disk.mount);
        let leased = mounts.find(|mount| mount.id == selection.place);
        let lane = selection.lane.or(leased.map(|mount| mount.lane));
        let asked = Lease {
            key: req.key,
            machine: self.snapshot.machine.id(),
            place: selection.place,
            volume: selection.volume,
            generation: Generation::of(&map.stamp),
            bytes: req.disk_bytes,
            scratch: false,
        };
        let lease = asked.renewed(Some(&map), &self.holds(), lane.as_ref());
        VolumeLease::rooted(lease.map_err(refusal)?, volumes)
    }

    /// The lease of `key` in the map of now, written when that is another map than before. The place may have come
    /// back as another volume: then nothing is addressed through it, and the lease stands as it was.
    fn address(&mut self, key: Id, volumes: &dyn Volumes) -> Result<Record, Error> {
        let map = self.probe(volumes)?;
        let held = self.snapshot.volumes.get(&key).ok_or(Error::Invalid)?;
        let lease = held.lease.addressed(&map).map_err(Verdict::NoAnswer);
        let now = VolumeLease::rooted(lease.map_err(refusal)?, volumes)?;
        if *held != now {
            self.snapshot.volumes.insert(key, now);
            self.sync()?;
        }
        self.snapshot.record(key).ok_or(Error::Invalid)
    }

    /// Takes from the scalar what is leased on the scratch: those bytes are the scratch's as well.
    pub(super) fn charge_scalar(&self, facts: &mut Facts) {
        let leases = self.snapshot.volumes.values().map(|held| &held.lease);
        for lease in leases.filter(|lease| lease.scratch) {
            facts.free_disk = facts.free_disk.saturating_sub(lease.bytes);
        }
    }
}
