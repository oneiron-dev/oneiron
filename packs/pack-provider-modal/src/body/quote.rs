//! `compute.rent.quote`: the exact offers for a workload, priced to the end of the box, and why there is none.

use super::account::Bound;
use super::{Entry, answer, unreadable};
use crate::price::{self, GPUS, Size, Tariff};
use crate::wire::{self, Meter};
use crate::{PACK, declaration, guard, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Batch;
use forms_compute::kit::{idem, moment, money, whole};
use forms_compute::names::{unit, words as said};
use forms_compute::rent::{Caps, ComputeOffer, QuoteAsk, QuoteReply, RequestCtx, UpOutcome};
use forms_compute::seen::Blocked;
use forms_compute::{
    Arch, BillUnit, BillUnitClass, Capacity, CashRisk, ComputeSpec, DeviceClaim, DeviceSlot,
    FundingTier, MountMode, NetworkEgress, Os, Preemptible, V1, VolumeMount, WorkloadKind,
};

/// Modal ends every box within a day of its create.
const RUN_MS_MAX: u64 = 86_400_000 - price::STARTUP_MS;
/// How long an offer stands: the volumes and the bill it was made under move.
const STANDS_MS: u64 = 600_000;
/// The image keys the control app maps.
const IMAGES: [&str; 2] = ["", "rust-1.93"];
/// The most one box may have: 64 cores of two vCPUs, 336 GiB of memory, and the disk every box has.
const VCPUS_MAX: u32 = 128;
const MEMORY_MIB_MAX: u64 = 336 * 1_024;
const DISK_MIB_MAX: u64 = 512 * 1_024;
const MEMORY_MIB_MIN: u64 = 128;

/// The kind a claim names an accelerator by, and the class of a box without one.
const GPU: Name = Name::new("gpu");
const CPU_CLASS: &str = "cpu";

pub(super) fn blocked(word: Name, needs: Option<u64>, has: Option<u64>) -> Blocked {
    Blocked {
        word,
        key: None,
        needs,
        has,
        clears_at: None,
    }
}

fn dollars() -> BillUnit {
    BillUnit {
        class: BillUnitClass::Credit,
        name: unit::USD_MICRO,
    }
}

/// What no box here ever has.
pub(super) fn never(spec: &ComputeSpec, unit: &BillUnit, funding: &FundingTier) -> Vec<Blocked> {
    let (ext, res) = (&spec.ext, &spec.resources);
    let no = |has_not: bool, word: Name| has_not.then(|| blocked(word, None, None));
    let over = |needs: u64, has: u64, word: Name| {
        (needs > has).then(|| blocked(word, Some(needs), Some(has)))
    };
    let disk = res.disk_mib.saturating_add(ext.scratch_mib);
    [
        no(ext.isolation_tier != guard::ISOLATION, said::ISOLATION),
        // A list of addresses stands under an id this pack cannot read.
        no(
            !matches!(
                ext.network_egress,
                NetworkEgress::None | NetworkEgress::Direct
            ),
            said::EGRESS,
        ),
        // Modal may take any sandbox back, and sells none that it may not.
        no(
            ext.preemptible == Preemptible::Required,
            said::INTERRUPTIBLE,
        ),
        no(
            ext.workload_kind == WorkloadKind::WarmPoolSlot || !res.tools.is_empty(),
            said::UNSUPPORTED,
        ),
        no(ext.arch == Arch::Aarch64 || ext.os == Os::Macos, said::ARCH),
        no(!IMAGES.contains(&ext.image.as_str()), said::IMAGE),
        no(!mounts_held(&ext.volume_mounts), said::MOUNT),
        // Nothing here proves that Modal stops before it bills money.
        no(
            matches!(funding, FundingTier::OnDemandCash { .. }),
            said::UNSUPPORTED,
        ),
        no(*unit != dollars(), said::UNPRICED),
        no(ext.cold_start_ms_max.is_some(), said::NO_START_BOUND),
        no(ext.run_ms == 0, said::BAD_FORM),
        over(ext.run_ms, RUN_MS_MAX, said::DEADLINE),
        over(res.threads.into(), VCPUS_MAX.into(), said::TOO_LARGE),
        over(res.memory_mib, MEMORY_MIB_MAX, said::TOO_LARGE),
        over(disk, DISK_MIB_MAX, said::TOO_LARGE),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Scratch volumes made with the box, each in a place of its own. No other volume is known here by its id.
fn mounts_held(mounts: &[VolumeMount]) -> bool {
    let held = |(at, one): (usize, &VolumeMount)| {
        one.scratch
            && one.mode == MountMode::ReadWrite
            && one.write_growth_mib > 0
            && whole::guest_path(&one.target).is_some()
            && mounts[..at].iter().all(|other| {
                other.volume != one.volume && !whole::paths_overlap(&other.target, &one.target)
            })
    };
    mounts.iter().enumerate().all(held)
}

/// What the scratch volumes of a workload may grow to in sum.
pub(super) fn growth(mounts: &[VolumeMount]) -> Option<u64> {
    money::sum(mounts.iter().map(|one| one.write_growth_mib))?.checked_mul(guard::MIB)
}

/// The boxes that hold a workload: one size, with each accelerator that meets its claim.
pub(super) fn sizes(spec: &ComputeSpec) -> Vec<Size> {
    let res = &spec.resources;
    let size = |gpu| Size {
        vcpus: res.threads.max(1),
        memory_mib: res.memory_mib.max(MEMORY_MIB_MIN),
        gpu,
    };
    let meets = |claim: &DeviceClaim, (name, memory_mib): &(&str, u64)| {
        claim.kind == GPU
            && claim.count == 1
            && claim.memory_mib <= *memory_mib
            && claim.features.iter().all(|feature| feature == name)
    };
    match res.devices.as_slice() {
        [] => vec![size(None)],
        [claim] => {
            let these = GPUS.iter().filter(|gpu| meets(claim, gpu));
            these.map(|(name, _)| size(Some(*name))).collect()
        }
        _ => Vec::new(),
    }
}

pub(super) fn class(size: &Size) -> &'static str {
    size.gpu.unwrap_or(CPU_CLASS)
}

/// A workspace whose own control app answers, and which Modal billed nothing.
pub(super) struct Open {
    pub tariff: Tariff,
    pub meter: Meter,
}

impl Entry<'_> {
    pub(super) fn quote(&self, ask: QuoteAsk) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        let mut denials = never(&ask.spec, &ask.unit, &ask.funding);
        let mut offers = Vec::new();
        if denials.is_empty() {
            match self.open(&bound)? {
                Ok(open) => match self.room(&bound, &open.meter, &ask.spec.ext.volume_mounts) {
                    Ok(()) => (offers, denials) = offered(&ask, &open.tariff, self.cx.at),
                    Err(why) => denials.push(why),
                },
                Err(word) => denials.push(blocked(word, None, None)),
            }
        }
        offers.truncate(ask.offers_max as usize);
        let reply = QuoteReply {
            v: V1,
            capabilities: caps(&bound),
            capacity: offers.iter().map(|one| one.capacity.clone()).collect(),
            offers,
            denials,
            as_of: self.cx.at,
        };
        answer(&reply, Batch::new())
    }

    /// The prices and the meter of the workspace, or why nothing is made in it.
    pub(super) fn open(&self, bound: &Bound) -> Result<Result<Open, Name>, Refusal> {
        if !self.is_ours(bound)? {
            return Ok(Err(words::WRONG_CONTROL_APP));
        }
        let far = self.read(bound, wire::tariff())?;
        let tariff = wire::tariff_seen(&far).ok_or_else(|| unreadable("the tariff"))?;
        let (meter, _) = self.reading(bound, self.cx.at)?;
        if meter.billed > 0 {
            return Ok(Err(words::BILLED));
        }
        if meter.tariff != tariff.id || !guard::control_app_bounded(&tariff) {
            return Ok(Err(said::UNPRICED));
        }
        Ok(Ok(Open { tariff, meter }))
    }

    /// Whether the app at the account's address is the one this pack carries.
    pub(super) fn is_ours(&self, bound: &Bound) -> Result<bool, Refusal> {
        let app = self.app_of(bound)?;
        Ok(app.api == 1 && app.digest == wire::control_app())
    }

    /// Whether the volumes of a workload fit under the cap, beside all that stand and all that were asked for.
    pub(super) fn room(
        &self,
        bound: &Bound,
        meter: &Meter,
        mounts: &[VolumeMount],
    ) -> Result<(), Blocked> {
        if mounts.is_empty() {
            return Ok(());
        }
        let named = |name: &String| meter.volumes.iter().any(|one| one.name == *name);
        if mounts
            .iter()
            .any(|one| named(&wire::volume_name(&one.volume)))
        {
            return Err(blocked(said::VOLUME_HELD, None, None));
        }
        // A volume whose size nobody knows may be any.
        let peaks = meter.volumes.iter().map(|one| {
            let peak_mib = one.size_mib?.max(one.peak_mib);
            peak_mib.checked_mul(guard::MIB)
        });
        let peaks: Option<Vec<u64>> = peaks.collect();
        let peaks = peaks
            .filter(|_| meter.whole)
            .ok_or_else(|| blocked(said::PARTIAL_READING, None, None))?;
        let cap = bound.terms.volume_cap_bytes;
        let over = |needs| blocked(words::VOLUME_CAP, needs, Some(guard::cap(cap)));
        let growth = growth(mounts).ok_or_else(|| over(None))?;
        let rows = self.requests().into_iter();
        let pending = rows.filter_map(|(_, _, row)| match row.about {
            crate::forms::About::Create {
                ctx,
                ends_at,
                volumes,
                growth_bytes,
                ..
            } if ctx.account == bound.account
                && ends_at > self.cx.at
                && !volumes.iter().all(named)
                && !matches!(
                    row.told,
                    Some(UpOutcome::DefinitelyUnsent | UpOutcome::RejectedFinal)
                ) =>
            {
                Some(growth_bytes)
            }
            _ => None,
        });
        let pending = money::sum(pending).ok_or_else(|| over(None))?;
        match guard::volumes_fit(&peaks, pending, growth, guard::UNSEEN_MARGIN_BYTES, cap) {
            true => Ok(()),
            false => Err(over(Some(growth))),
        }
    }
}

fn offered(ask: &QuoteAsk, tariff: &Tariff, now: Moment) -> (Vec<ComputeOffer>, Vec<Blocked>) {
    if !ask.region.is_empty() {
        return (Vec::new(), vec![blocked(said::REGION, None, None)]);
    }
    let (mut offers, mut denials) = (Vec::new(), Vec::new());
    for size in sizes(&ask.spec) {
        if ask.class.is_empty() || ask.class == class(&size) {
            match offer(&ask.ctx, &ask.spec, &size, tariff, &ask.funding, now) {
                Ok(offer) => offers.push(offer),
                Err(why) => denials.push(why),
            }
        }
    }
    if offers.is_empty() && denials.is_empty() {
        denials.push(blocked(said::UNSUPPORTED, None, None));
    }
    offers.sort_by_key(|one| one.maximum);
    (offers, denials)
}

/// The one offer of a size at a moment: the same things always make the same offer, so a create is checked against
/// it whole.
pub(super) fn offer(
    ctx: &RequestCtx,
    spec: &ComputeSpec,
    size: &Size,
    tariff: &Tariff,
    funding: &FundingTier,
    now: Moment,
) -> Result<ComputeOffer, Blocked> {
    let ext = &spec.ext;
    let unpriced = || blocked(said::UNPRICED, None, None);
    let facts = price::facts(tariff, size, ext.run_ms, now).ok_or_else(unpriced)?;
    let maximum = price::maximum(&facts).ok_or_else(unpriced)?;
    let in_time = || {
        let span = price::span_ms(ext.run_ms)?;
        let expires = moment::after(now, STANDS_MS)?;
        let latest = moment::before(ext.deadline, span)?.min(expires);
        let ends_at = moment::after(latest, span)?;
        (now < latest).then_some((expires, latest, ends_at))
    };
    let (expires, latest_accept, ends_at) =
        in_time().ok_or_else(|| blocked(said::DEADLINE, None, Some(ext.deadline.0)))?;
    let device = |(name, memory_mib): &(&str, u64)| DeviceSlot {
        id: (*name).into(),
        kind: GPU,
        memory_mib: *memory_mib,
        free_mib: *memory_mib,
        features: vec![(*name).into()],
        shareable: false,
        held_alone: false,
        sharers: 0,
    };
    let devices = GPUS.iter().filter(|(name, _)| size.gpu == Some(*name));
    Ok(ComputeOffer {
        v: V1,
        provider: PACK,
        provider_pin: idem::provider_pin(&declaration().pin()),
        account: ctx.account,
        workspace: ctx.workspace,
        project: ctx.project,
        class: class(size).into(),
        region: String::new(),
        isolation: guard::ISOLATION,
        preemptible: false,
        egress: ext.network_egress.clone(),
        image: ext.image.clone(),
        capacity: Capacity {
            threads: size.vcpus,
            memory_mib: size.memory_mib,
            disk_mib: DISK_MIB_MAX,
            devices: devices.map(device).collect(),
            tools: Vec::new(),
            arch: Arch::X86_64,
            os: Os::Linux,
            empty: true,
        },
        unit: dollars(),
        maximum,
        facts,
        funding: funding.clone(),
        // Modal shows neither its usage limit nor whether a card stands behind the credit.
        cash: CashRisk::Unknown,
        termination: guard::termination(ext.run_ms),
        settle: price::SETTLE,
        start_bound_ms: None,
        quoted_at: now,
        expires,
        latest_accept,
        ends_at,
        bucket: None,
        pay: None,
    })
}

fn caps(bound: &Bound) -> Caps {
    Caps {
        isolation: vec![guard::ISOLATION],
        egress: vec![NetworkEgress::None, NetworkEgress::Direct],
        workloads: vec![WorkloadKind::BatchJob, WorkloadKind::InteractiveSandbox],
        arch: vec![Arch::X86_64],
        os: vec![Os::Linux],
        devices: vec![GPU],
        regions: Vec::new(),
        termination: vec![guard::termination(RUN_MS_MAX)],
        settle: price::SETTLE,
        run_ms_max: RUN_MS_MAX,
        storage_cap_bytes: Some(guard::cap(bound.terms.volume_cap_bytes)),
        volumes: true,
        exec: true,
        warm_claim: false,
        snapshot: false,
    }
}
