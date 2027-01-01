//! Whether a place to run has what a workload needs. Everything is compared exactly or by a checked sum: a fence is
//! equal or it is not, a network is the one asked for or it is not, and a sum that does not fit a number fits nowhere.

use crate::forms::seen::Blocked;
use crate::forms::{
    Arch, Capacity, CodeTrust, ComputeSpec, DeviceSlot, IsolationTier, MountMode, NetworkEgress,
    Os, Preemptible, Request, Sharing, SpecExt, VolumeMount, kit::whole,
};
use crate::names::words;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use std::collections::{BTreeMap, BTreeSet};

/// One place to run, as it is offered.
#[derive(Clone, Copy, Debug)]
pub struct Site<'a> {
    pub capacity: &'a Capacity,
    pub isolation: IsolationTier,
    /// The fence inside a machine of its own, where one was proved.
    pub inner: Option<IsolationTier>,
    pub egress: &'a NetworkEgress,
    pub preemptible: bool,
    /// The image it would run; the one asked for, or any when none was.
    pub image: &'a str,
    /// From the yes to ready, at most; `None`: nobody proved one.
    pub start_bound_ms: Option<u64>,
    /// It can mount a volume.
    pub volumes: bool,
    /// What is made there is gone by then.
    pub until: Moment,
}

/// What a fit takes of the place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fit {
    /// The devices, by id and in the order of their ids.
    pub devices: Vec<String>,
}

pub fn blocked(word: Name) -> Blocked {
    Blocked {
        word,
        key: None,
        needs: None,
        has: None,
        clears_at: None,
    }
}

pub fn short(word: Name, needs: u64, has: u64) -> Blocked {
    Blocked {
        needs: Some(needs),
        has: Some(has),
        ..blocked(word)
    }
}

pub fn at_most(word: Name, needs: u64, has: u64) -> Result<(), Blocked> {
    let over = (needs > has).then(|| short(word, needs, has));
    over.map_or(Ok(()), Err)
}

/// Whose code an order runs. It is the vault's own only where the vault's store holds the workload it names, pinned and
/// not withdrawn, and an Owner placed it in person, through no program: then the very bytes he vouches for are the ones
/// that run. Everything else is foreign to the machine it lands on. No caller says it of himself.
pub fn trust_of(pinned_here: bool, placed_by_an_owner_in_person: bool) -> CodeTrust {
    if pinned_here && placed_by_an_owner_in_person {
        CodeTrust::Own
    } else {
        CodeTrust::Foreign
    }
}

/// What makes the spec itself unusable, wherever it would run.
pub fn well_formed(spec: &ComputeSpec) -> Result<(), Blocked> {
    let ext = &spec.ext;
    if ext.run_ms == 0 || ext.deadline.0 < ext.run_ms {
        return Err(short(words::DEADLINE, ext.run_ms, ext.deadline.0));
    }
    disk(spec).ok_or_else(|| blocked(words::TOO_LARGE))?;
    mounts(&ext.volume_mounts)
}

/// The disk it needs: what it keeps and what ends with it.
pub fn disk(spec: &ComputeSpec) -> Option<u64> {
    spec.resources.disk_mib.checked_add(spec.ext.scratch_mib)
}

/// The mounts of one workload: each at its own place, and written to only by a bound.
pub fn mounts(mounts: &[VolumeMount]) -> Result<(), Blocked> {
    let wrong = || blocked(words::MOUNT);
    for (n, one) in mounts.iter().enumerate() {
        whole::guest_path(&one.target).ok_or_else(wrong)?;
        let bounded = match one.mode {
            MountMode::ReadOnly => one.write_growth_mib == 0,
            MountMode::ReadWrite => one.write_growth_mib > 0,
        };
        let apart = mounts[..n].iter().all(|other| {
            !whole::paths_overlap(&one.target, &other.target) && one.volume != other.volume
        });
        if !bounded || !apart {
            return Err(wrong());
        }
    }
    Ok(())
}

/// The fence holds: it is the one asked for, and it is one around code that is not the vault's own.
pub fn fence(
    want: IsolationTier,
    have: IsolationTier,
    inner: Option<IsolationTier>,
    trust: CodeTrust,
) -> Result<(), Blocked> {
    if want != have {
        return Err(blocked(words::ISOLATION));
    }
    let fences = |tier| matches!(tier, IsolationTier::MicroVm | IsolationTier::Container);
    match (trust, have) {
        (CodeTrust::Foreign, IsolationTier::Host) => Err(blocked(words::FOREIGN_ON_HOST)),
        // A machine of its own says where the code runs, and holds nothing in.
        (CodeTrust::Foreign, IsolationTier::DedicatedVm) if !inner.is_some_and(fences) => {
            Err(blocked(words::ISOLATION))
        }
        _ => Ok(()),
    }
}

/// Whether the workload fits, and every reason why not.
pub fn fits(
    spec: &ComputeSpec,
    trust: CodeTrust,
    site: &Site<'_>,
    now: Moment,
) -> Result<Fit, Vec<Blocked>> {
    let (ext, has) = (&spec.ext, site.capacity);
    let mut why: Vec<Blocked> = Vec::new();
    why.extend(well_formed(spec).err());
    why.extend(fence(ext.isolation_tier, site.isolation, site.inner, trust).err());
    if ext.network_egress != *site.egress {
        why.push(blocked(words::EGRESS));
    }
    let interrupted = match ext.preemptible {
        Preemptible::Required => site.preemptible,
        Preemptible::Allowed => true,
        Preemptible::Forbidden => !site.preemptible,
    };
    if !interrupted {
        why.push(blocked(words::INTERRUPTIBLE));
    }
    if !ext.image.is_empty() && ext.image != site.image {
        why.push(blocked(words::IMAGE));
    }
    let arch = ext.arch == Arch::Any || ext.arch == has.arch;
    let os = ext.os == Os::Any || ext.os == has.os;
    if !arch || !os {
        why.push(blocked(words::ARCH));
    }
    if !ext.volume_mounts.is_empty() && !site.volumes {
        why.push(blocked(words::MOUNT));
    }
    why.extend(start(ext, site.start_bound_ms, now, site.until).err());
    why.extend(sizes(&spec.resources, disk(spec), has));
    let devices = match devices(&spec.resources, &has.devices) {
        Ok(devices) => devices,
        Err(short) => {
            why.push(short);
            Vec::new()
        }
    };
    if why.is_empty() {
        Ok(Fit { devices })
    } else {
        Err(why)
    }
}

/// Ready in time, on a bound that was proved, and done before its deadline and before it is gone. Asked when a place is
/// chosen and again whenever something leaves: what waited meanwhile may fit no more.
pub fn start(ext: &SpecExt, bound: Option<u64>, now: Moment, until: Moment) -> Result<(), Blocked> {
    let until = until.min(ext.deadline);
    let timed = ext.cold_start_ms_max.is_some() || ext.ready_by.is_some();
    let bound = match bound {
        Some(bound) => bound,
        None if timed => return Err(blocked(words::NO_START_BOUND)),
        None => 0,
    };
    if let Some(most) = ext.cold_start_ms_max.filter(|most| bound > *most) {
        return Err(short(words::NO_START_BOUND, bound, most));
    }
    let ready = now.0.checked_add(bound);
    let in_time = |by: Moment| ready.is_some_and(|ready| ready <= by.0);
    if ext.ready_by.is_some_and(|by| !in_time(by)) {
        return Err(blocked(words::DEADLINE));
    }
    let done = ready.and_then(|ready| ready.checked_add(ext.run_ms));
    match done {
        Some(done) if done <= until.0 => Ok(()),
        done => Err(short(words::DEADLINE, done.unwrap_or(u64::MAX), until.0)),
    }
}

fn sizes(asked: &Request, disk: Option<u64>, has: &Capacity) -> Vec<Blocked> {
    let pairs = [
        (u64::from(asked.threads), u64::from(has.threads)),
        (asked.memory_mib, has.memory_mib),
        (disk.unwrap_or(u64::MAX), has.disk_mib),
    ];
    let over = pairs.into_iter().filter(|(needs, has)| needs > has);
    let mut why: Vec<Blocked> = over
        .map(|(needs, has)| short(words::TOO_LARGE, needs, has))
        .collect();
    if asked.whole_machine && !has.empty {
        why.push(blocked(words::BUSY));
    }
    let there = |tool: &crate::forms::Tool| {
        let same = |one: &&crate::forms::Tool| {
            one.name == tool.name && (tool.version.is_empty() || one.version == tool.version)
        };
        has.tools.iter().any(|one| same(&one))
    };
    if !asked.tools.iter().all(there) {
        why.push(blocked(words::UNSUPPORTED));
    }
    why
}

/// Whether the device can serve one unit of the claim.
fn serves(claim: &crate::forms::DeviceClaim, device: &DeviceSlot) -> bool {
    let alone = claim.sharing == Sharing::Exclusive || claim.memory_mib == 0;
    let free = if alone {
        !device.held_alone && device.sharers == 0 && device.memory_mib >= claim.memory_mib
    } else {
        device.shareable
            && !device.held_alone
            && device.free_mib.min(device.memory_mib) >= claim.memory_mib
    };
    let featured = claim
        .features
        .iter()
        .all(|feature| device.features.contains(feature));
    claim.kind == device.kind && free && featured
}

/// One device for each unit claimed, none twice: a whole matching when there is one, by augmenting paths, and of all
/// of them the one whose ids come first. A rare device is never spent on a claim that another could serve.
///
/// The devices are offered in the order of their ids, and one that was ever matched stays matched: what is matched
/// after each is the first set of its size, whatever order the claims and the devices came in.
pub fn devices(asked: &Request, slots: &[DeviceSlot]) -> Result<Vec<String>, Blocked> {
    let claimed = asked
        .devices
        .iter()
        .try_fold(0u64, |sum, claim| sum.checked_add(u64::from(claim.count)));
    // An id that stands twice is one device, and as it cannot be told which word on it is true, it is none.
    let mut by_id: BTreeMap<&str, Option<&DeviceSlot>> = BTreeMap::new();
    for slot in slots {
        by_id
            .entry(&slot.id)
            .and_modify(|one| *one = None)
            .or_insert(Some(slot));
    }
    let slots: Vec<&DeviceSlot> = by_id.into_values().flatten().collect();
    let has = slots.len() as u64;
    let Some(claimed) = claimed.filter(|claimed| *claimed <= has) else {
        return Err(short(words::TOO_LARGE, claimed.unwrap_or(u64::MAX), has));
    };
    let units = asked.devices.iter().enumerate();
    let units: Vec<usize> = units
        .flat_map(|(n, claim)| (0..claim.count).map(move |_| n))
        .collect();
    let mut held: Vec<Option<usize>> = vec![None; units.len()];
    let fits = |slot: usize, unit: usize| serves(&asked.devices[units[unit]], slots[slot]);
    for slot in 0..slots.len() {
        augment(slot, &fits, &mut held, &mut BTreeSet::new());
    }
    let taken = held.iter().flatten().count() as u64;
    if taken < claimed {
        return Err(short(words::UNSUPPORTED, claimed, taken));
    }
    let taken: BTreeSet<usize> = held.into_iter().flatten().collect();
    Ok(taken
        .into_iter()
        .map(|slot| slots[slot].id.clone())
        .collect())
}

/// Finds the slot a unit, moving the slots that hold one to another where that frees it.
fn augment(
    slot: usize,
    fits: &impl Fn(usize, usize) -> bool,
    held: &mut [Option<usize>],
    tried: &mut BTreeSet<usize>,
) -> bool {
    for unit in 0..held.len() {
        if !fits(slot, unit) || !tried.insert(unit) {
            continue;
        }
        if held[unit].is_none_or(|other| augment(other, fits, held, tried)) {
            held[unit] = Some(slot);
            return true;
        }
    }
    false
}
