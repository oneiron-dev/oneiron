//! Which mapped volume takes the bytes of a named disk.
//!
//! One [`plan`] answers whoever asks: the reads `gpu.storage.fit` and `gpu.storage.check`, the assessment of an
//! order, its placement, the check before its launch, and the journal of the host that starts it. A request that
//! names no disk keeps the machine's scalar (`ScopeFacts::disk_free_mib`): nothing here binds it.

mod book;

pub(crate) use book::{Asker, Book, Claim, storage};
pub use book::{Leases, Placed};

use super::admission::Generation;
use super::snapshot::{Disk, Reading, Snapshot, State};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Where bytes would go: the whole plan, whatever it says.
pub const FIT: Name = Name::new("gpu.storage.fit");
/// The same plan for a caller that goes on only when it fits: any other verdict is a refusal.
pub const CHECK: Name = Name::new("gpu.storage.check");
/// The leases on one volume, keyed by the machine's id, `/`, then the volume's; written by the placing loop alone.
pub const LEASE: Name = Name::new("gpu.disk_lease");

pub const FAST: Name = Name::new("fast");
pub const SCRATCH: Name = Name::new("scratch");
pub const COLD: Name = Name::new("cold");

/// The bound of a scope that keeps an attempt's payload on the one volume its launch names. In a pin's `require` it
/// asks for the scratch; followed by `.` and a role, or the id of a place in hex, for that one. Several are an
/// ordered list, of which the first that fits is taken.
pub const BOUND: Name = Name::new("gpu.require.disk");
/// In a launch, before the leased volume's id in hex, beside `gpu.require.disk.<the leased place>`.
const VOLUME_BOUND: &str = "gpu.require.volume.";
/// In a launch, before `world.`, `facet.`, `relationship.` or `project.` and the id in hex which the place of the
/// order has there. An axis with no such bound is whole.
const LANE_BOUND: &str = "gpu.require.lane.";

const MIB: u64 = 1024 * 1024;

/// One entry of an ordered list: one mapped place, or every place of a role in the order the machine maps them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Spot {
    Place(Id),
    Role(Name),
}

/// Where would `bytes` go on `machine`? An empty list is the default one: fast, scratch, then cold; for a booking
/// the scratch, which is what a job gets that names no place.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub machine: Id,
    pub bytes: u64,
    pub places: Vec<Spot>,
    /// The bytes are a job's: the scratch must hold its own reserve too, wherever they go.
    pub booking: bool,
}

/// Whether a place takes the bytes. A full disk and a disk nobody can vouch for are never the same answer.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Fits,
    /// Measured, and too small.
    NoRoom,
    NoAnswer(Why),
}

/// Why nobody can say. None of these is room, and none is a full disk.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The machine published no sample: a host that offers its scalar alone cannot vouch for a named disk.
    NoSample,
    /// The sample is too old, or its map is older than the lease it is asked about.
    Stale,
    /// The machine maps no such place for whoever asks.
    NotMapped,
    /// The probe of the place ran out of time, or the host cannot measure it.
    NotMeasured,
    /// The figures contradict each other, or are no number of bytes.
    Unsound,
    /// The leased place is another volume now.
    Moved,
    /// The attempt was placed with no lease.
    NoLease,
}

/// One place the ask came to, or an entry of its list that came to none.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub asked: Spot,
    pub place: Option<Id>,
    pub volume: Option<Id>,
    /// The bytes a new claim may take there: none without an answer, 0 when the reserve itself is not whole.
    pub room: Option<u64>,
    pub verdict: Verdict,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub machine: Id,
    pub bytes: u64,
    /// The map the verdicts were read from.
    pub generation: Option<Generation>,
    /// Every candidate, in the order asked.
    pub candidates: Vec<Candidate>,
    /// For a booking: whether the scratch holds its reserve beside what is promised there.
    pub scratch: Option<Verdict>,
    /// The index of the first candidate that takes the bytes, when the booking's scratch allows it.
    pub first: Option<u32>,
}

/// Bytes promised under a key, whether or not the machine's sample shows them yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    pub key: Id,
    pub on: On,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Volume(Id),
    /// A request that names no disk went to the scratch: every scratch volume bears it.
    Scratch,
}

/// The claim of one placement key on the volume that was chosen for it. A retry has a key, and so a lease, of its
/// own: whatever ends the one says nothing of the other.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Lease {
    pub key: Id,
    pub machine: Id,
    pub place: Id,
    pub volume: Id,
    /// The map in which the place was that volume.
    pub generation: Generation,
    pub bytes: u64,
    /// A scratch place lies on the volume too: the scalar of requests that name no disk bears the bytes as well.
    pub scratch: bool,
}

/// A figure of the sample, which counts in MiB, as bytes.
fn bytes(mib: u64) -> Result<u64, Why> {
    mib.checked_mul(MIB).ok_or(Why::Unsound)
}

fn known(disk: &Disk) -> Option<&Reading> {
    match &disk.state {
        State::Known(reading, _) => Some(reading),
        State::Timeout | State::Unsupported => None,
    }
}

/// A place has the disks of every lane it lies in, and of those that lie in it. A foreign lane's are not its own.
pub(super) fn serves(disk: &Disk, place: &Place) -> bool {
    let lane = &disk.mount.lane;
    place.is_inside(lane) || lane.is_inside(place)
}

fn is_scratch(map: &Snapshot, volume: Id) -> bool {
    let on_it = |disk: &&Disk| disk.mount.volume == volume;
    map.places
        .iter()
        .filter(on_it)
        .any(|disk| disk.mount.role == SCRATCH)
}

impl Spot {
    fn names(&self, disk: &Disk) -> bool {
        match self {
            Spot::Place(id) => disk.mount.id == *id,
            Spot::Role(role) => disk.mount.role == *role,
        }
    }
}

impl Ask {
    fn listed(&self) -> Vec<Spot> {
        match (self.places.is_empty(), self.booking) {
            (false, _) => self.places.clone(),
            (true, true) => vec![Spot::Role(SCRATCH)],
            (true, false) => [FAST, SCRATCH, COLD].map(Spot::Role).to_vec(),
        }
    }
}

impl Verdict {
    fn of(room: Result<Option<u64>, Why>, bytes: u64) -> Verdict {
        match room {
            Ok(Some(room)) if bytes <= room => Verdict::Fits,
            Ok(_) => Verdict::NoRoom,
            Err(why) => Verdict::NoAnswer(why),
        }
    }

    /// The pack's word for it: why an order waits, a launch ends or a check refuses.
    pub fn word(self) -> Option<Name> {
        match self {
            Verdict::Fits => None,
            Verdict::NoRoom => Some(words::DISK_SHORT),
            Verdict::NoAnswer(_) => Some(words::DISK_UNKNOWN),
        }
    }
}

/// One volume, whatever places lie on it: its free bytes are all of theirs together, and it keeps the largest
/// reserve any of them has.
struct Volume<'a> {
    id: Id,
    scratch: bool,
    free: u64,
    reserve: u64,
    readings: Vec<&'a Reading>,
    running: &'a [(Id, Option<Moment>)],
}

impl<'a> Volume<'a> {
    fn of(map: &'a Snapshot, id: Id) -> Result<Volume<'a>, Why> {
        let aliases = || map.places.iter().filter(|disk| disk.mount.volume == id);
        let readings: Vec<&Reading> = aliases().filter_map(known).collect();
        if readings.iter().any(|r| r.total == 0 || r.free > r.total) {
            return Err(Why::Unsound);
        }
        let free = readings.iter().map(|reading| reading.free).min();
        let reserve = aliases().map(|disk| disk.reserve.max(disk.mount.floor));
        Ok(Volume {
            id,
            scratch: is_scratch(map, id),
            free: bytes(free.ok_or(Why::NotMeasured)?)?,
            reserve: bytes(reserve.max().unwrap_or(0))?,
            readings,
            running: &map.load.running,
        })
    }

    /// What `hold` still takes that the sample does not show: of the disk whatever its folder has not written yet,
    /// of a quota the whole until the sample names the key, since from then on the machine's `booked` counts it.
    fn unshown(&self, hold: &Hold) -> (u64, u64) {
        let here = match hold.on {
            On::Volume(volume) => volume == self.id,
            On::Scratch => self.scratch,
        };
        if !here {
            return (0, 0);
        }
        let folders = self.readings.iter().flat_map(|reading| &reading.folders);
        let written = folders
            .filter(|(key, _)| *key == hold.key)
            .map(|(_, mib)| mib.saturating_mul(MIB))
            .min();
        let counted = written.is_some() || self.running.iter().any(|(key, _)| *key == hold.key);
        (
            hold.bytes.saturating_sub(written.unwrap_or(0)),
            if counted { 0 } else { hold.bytes },
        )
    }

    /// The bytes of every hold together, of the disk and of a quota; `None` when they are more than any disk has.
    fn promised(&self, holds: &[Hold]) -> Option<(u64, u64)> {
        let mut parts = holds.iter().map(|hold| self.unshown(hold));
        parts.try_fold((0_u64, 0_u64), |(disk, quota), (more, claimed)| {
            Some((disk.checked_add(more)?, quota.checked_add(claimed)?))
        })
    }
}

/// One sample as one asker may use it.
struct Sight<'a> {
    map: Result<&'a Snapshot, Why>,
    holds: &'a [Hold],
    place: Option<&'a Place>,
}

impl<'a> Sight<'a> {
    fn new(
        map: Option<&'a Snapshot>,
        holds: &'a [Hold],
        machine: Id,
        place: Option<&'a Place>,
    ) -> Sight<'a> {
        let map = match map {
            Some(map) if map.stamp.machine != machine => Err(Why::NoSample),
            Some(map) if map.stale => Err(Why::Stale),
            Some(map) => Ok(map),
            None => Err(Why::NoSample),
        };
        Sight { map, holds, place }
    }

    /// What a new claim may take at `disk`: the smaller of the room in its quota and of the volume's free bytes
    /// above the reserve, each less what is promised there and not shown yet. `None`: not even the reserve is whole.
    fn room(&self, disk: &Disk) -> Result<Option<u64>, Why> {
        known(disk).ok_or(Why::NotMeasured)?;
        let volume = Volume::of(self.map?, disk.mount.volume)?;
        let Some((unwritten, uncounted)) = volume.promised(self.holds) else {
            return Ok(None);
        };
        let above = volume.free.checked_sub(volume.reserve);
        let on_disk = above.and_then(|left| left.checked_sub(unwritten));
        let Some(quota) = disk.mount.quota else {
            return Ok(on_disk);
        };
        let unbooked = bytes(quota)?.checked_sub(bytes(disk.mount.booked)?);
        let in_quota = unbooked.and_then(|left| left.checked_sub(uncounted));
        Ok(on_disk.zip(in_quota).map(|(disk, quota)| disk.min(quota)))
    }

    fn judge(&self, asked: &Spot, bytes: u64) -> Vec<Candidate> {
        let nowhere = |why| Candidate {
            asked: asked.clone(),
            place: None,
            volume: None,
            room: None,
            verdict: Verdict::NoAnswer(why),
        };
        let map = match self.map {
            Ok(map) => map,
            Err(why) => return vec![nowhere(why)],
        };
        let its_own = |disk: &Disk| self.place.is_none_or(|place| serves(disk, place));
        let disks = map.places.iter();
        let judged: Vec<Candidate> = disks
            .filter(|disk| asked.names(disk) && its_own(disk))
            .map(|disk| {
                let room = self.room(disk);
                Candidate {
                    asked: asked.clone(),
                    place: Some(disk.mount.id),
                    volume: Some(disk.mount.volume),
                    room: room.ok().map(|room| room.unwrap_or(0)),
                    verdict: Verdict::of(room, bytes),
                }
            })
            .collect();
        if judged.is_empty() {
            return vec![nowhere(Why::NotMapped)];
        }
        judged
    }

    /// Whether every scratch the asker has holds its reserve beside what is promised there: one that is measured
    /// low closes the booking, and so does one nobody can vouch for.
    fn scratch(&self) -> Verdict {
        let judged = self.judge(&Spot::Role(SCRATCH), 0);
        let mut worst = Verdict::Fits;
        for verdict in judged.iter().map(|candidate| candidate.verdict) {
            worst = match (worst, verdict) {
                (Verdict::NoRoom, _) | (_, Verdict::NoRoom) => Verdict::NoRoom,
                (Verdict::NoAnswer(why), _) | (_, Verdict::NoAnswer(why)) => Verdict::NoAnswer(why),
                _ => Verdict::Fits,
            };
        }
        worst
    }
}

/// Judges every place `ask` lists, in its order, on `map` with `holds` standing on the machine. `place` is who
/// asks: only its own lanes are candidates ([`None`]: every lane), while the reserves and the holds of all lanes
/// count on a volume they share.
pub fn plan(map: Option<&Snapshot>, holds: &[Hold], ask: &Ask, place: Option<&Place>) -> Plan {
    let sight = Sight::new(map, holds, ask.machine, place);
    let listed = ask.listed();
    let candidates: Vec<Candidate> = listed
        .iter()
        .flat_map(|asked| sight.judge(asked, ask.bytes))
        .collect();
    let scratch = ask.booking.then(|| sight.scratch());
    let fits = |candidate: &Candidate| candidate.verdict == Verdict::Fits;
    let allowed = scratch.is_none_or(|verdict| verdict == Verdict::Fits);
    let first = candidates.iter().position(fits).filter(|_| allowed);
    Plan {
        machine: ask.machine,
        bytes: ask.bytes,
        generation: sight.map.ok().map(|map| Generation::of(&map.stamp)),
        candidates,
        scratch,
        first: first.and_then(|index| u32::try_from(index).ok()),
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Verdict::Fits => f.write_str("fits"),
            Verdict::NoRoom => f.write_str("no room"),
            Verdict::NoAnswer(why) => write!(f, "no answer ({why:?})"),
        }
    }
}

/// The whole plan in one line, for a refusal: every candidate in the order asked.
impl fmt::Display for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.bytes)?;
        for candidate in &self.candidates {
            match &candidate.asked {
                Spot::Place(id) => write!(f, "; {}", id.to_hex())?,
                Spot::Role(role) => write!(f, "; {role}")?,
            }
            write!(f, ": {}", candidate.verdict)?;
            if let Some(room) = candidate.room {
                write!(f, ", {room} bytes left")?;
            }
        }
        match self.scratch {
            Some(scratch) => write!(f, "; the scratch of a booking: {scratch}"),
            None => Ok(()),
        }
    }
}

impl Plan {
    /// The first fit: where the bytes go.
    pub fn first(&self) -> Option<&Candidate> {
        self.candidates.get(self.first? as usize)
    }

    /// The one verdict on the whole ask. No room is said only when it is certain: every candidate was measured and
    /// is too small, or the booking's scratch was measured and is.
    pub fn verdict(&self) -> Verdict {
        if self.first.is_some() {
            return Verdict::Fits;
        }
        let of = |candidate: &Candidate| candidate.verdict;
        let among = |wanted: fn(&Verdict) -> bool| self.candidates.iter().map(of).find(wanted);
        let anywhere = among(|verdict| *verdict == Verdict::Fits)
            .or_else(|| among(|verdict| matches!(verdict, Verdict::NoAnswer(_))))
            .unwrap_or(Verdict::NoRoom);
        match (self.scratch, anywhere) {
            (Some(Verdict::NoRoom), _) | (_, Verdict::NoRoom) => Verdict::NoRoom,
            (Some(unknown @ Verdict::NoAnswer(_)), _) => unknown,
            (_, anywhere) => anywhere,
        }
    }

    /// The first fit bound to `key`, on the map this plan was made from.
    pub fn lease(&self, key: Id, map: &Snapshot) -> Option<Lease> {
        let first = self.first()?;
        let volume = first.volume?;
        Some(Lease {
            key,
            machine: self.machine,
            place: first.place?,
            volume,
            generation: self.generation?,
            bytes: self.bytes,
            scratch: is_scratch(map, volume),
        })
    }
}

impl Lease {
    pub fn hold(&self) -> Hold {
        Hold {
            key: self.key,
            on: On::Volume(self.volume),
            bytes: self.bytes,
        }
    }

    /// This lease on the map as it is now. The leased place must still be the leased volume: once a machine has come
    /// back, an old path may lead to another disk.
    pub fn addressed(&self, map: &Snapshot) -> Result<Lease, Why> {
        let generation = Generation::of(&map.stamp);
        if map.stamp.machine != self.machine || generation < self.generation {
            return Err(Why::Stale);
        }
        let mut here = map.places.iter().filter(|d| d.mount.id == self.place);
        let first = here.next().ok_or(Why::NotMapped)?;
        if first.mount.volume != self.volume || here.any(|d| d.mount.volume != self.volume) {
            return Err(Why::Moved);
        }
        Ok(Lease {
            generation,
            scratch: is_scratch(map, self.volume),
            ..self.clone()
        })
    }

    /// The same claim judged again before anything is spent, beside every hold but its own: only the leased volume
    /// will do, and only while it still takes the bytes. The answer stands on the generation of `map`.
    pub fn renewed(
        &self,
        map: Option<&Snapshot>,
        holds: &[Hold],
        place: Option<&Place>,
    ) -> Result<Lease, Verdict> {
        let fresh = map
            .ok_or(Why::NoSample)
            .and_then(|map| self.addressed(map))
            .map_err(Verdict::NoAnswer)?;
        let others: Vec<Hold> = holds
            .iter()
            .filter(|hold| hold.key != self.key)
            .cloned()
            .collect();
        let ask = Ask {
            machine: self.machine,
            bytes: self.bytes,
            places: vec![Spot::Place(self.place)],
            booking: true,
        };
        match plan(map, &others, &ask, place).verdict() {
            Verdict::Fits => Ok(fresh),
            verdict => Err(verdict),
        }
    }

    /// What the launch of this lease requires of a scope that offers [`BOUND`]: the place, and the volume it was.
    fn bounds(&self) -> [Name; 2] {
        let place = format!("{BOUND}.{}", self.place.to_hex());
        let volume = format!("{VOLUME_BOUND}{}", self.volume.to_hex());
        [place, volume].map(|text| Name::parse(&text).expect("a bound and an id are a name"))
    }
}

fn id_of(text: &str) -> Option<Id> {
    Id::from_stored(&hex::decode::<33>(text)?)
}

/// The disks the requirements of a pin name, in their order. None: a request that has its scalar alone.
pub fn named(require: &[Name]) -> Vec<Spot> {
    let spot = |bound: &Name| {
        if *bound == BOUND {
            return Some(Spot::Role(SCRATCH));
        }
        let rest = bound.as_str().strip_prefix(BOUND.as_str())?;
        let rest = rest.strip_prefix('.')?;
        match id_of(rest) {
            Some(place) => Some(Spot::Place(place)),
            None => Name::parse(rest).ok().map(Spot::Role),
        }
    };
    require.iter().filter_map(spot).collect()
}

/// The place of an order as its launch carries it, beside the leased place and its volume: the machine that starts the
/// payload judges the disks for who asked, as the placement did, and not for the wider lane the leased disk may be of.
fn lane_bounds(place: &Place) -> Vec<Name> {
    let axes = [
        ("world", Axis::One(place.world)),
        ("facet", place.facet),
        ("relationship", place.relationship),
        ("project", place.project),
    ];
    let bound = |(name, axis): (&str, Axis)| match axis {
        Axis::Whole => None,
        Axis::One(id) => {
            let text = format!("{LANE_BOUND}{name}.{}", id.to_hex());
            Some(Name::parse(&text).expect("a bound and an id are a name"))
        }
    };
    axes.into_iter().filter_map(bound).collect()
}

/// The place of the order as the requirements of a launch carry it. `None`: a launch that does not say whose it is.
pub fn lane_of(require: &[Name]) -> Option<Place> {
    let one = |axis: &str| {
        let on_axis = |bound: &Name| {
            let rest = bound.as_str().strip_prefix(LANE_BOUND)?;
            id_of(rest.strip_prefix(axis)?.strip_prefix('.')?)
        };
        require.iter().find_map(on_axis)
    };
    let axis = |name: &str| one(name).map_or(Axis::Whole, Axis::One);
    Some(Place {
        world: one("world")?,
        facet: axis("facet"),
        relationship: axis("relationship"),
        project: axis("project"),
    })
}

/// The place and the volume the requirements of a launch bind its payload to: what a host hands to its journal.
pub fn selected(require: &[Name]) -> Option<(Id, Id)> {
    let place = named(require).into_iter().find_map(|spot| match spot {
        Spot::Place(place) => Some(place),
        Spot::Role(_) => None,
    })?;
    let volume = require
        .iter()
        .find_map(|bound| id_of(bound.as_str().strip_prefix(VOLUME_BOUND)?))?;
    Some((place, volume))
}

#[cfg(test)]
mod tests;
