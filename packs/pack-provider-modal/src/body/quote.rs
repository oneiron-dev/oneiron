//! `compute.rent.quote`: the exact offers for a workload, priced to the end of the box, and why there is none.

use super::*;
use std::collections::BTreeMap;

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

/// What no box here ever has.
pub(super) fn never(spec: &ComputeSpec, unit: &BillUnit, funding: &FundingTier) -> Vec<Blocked> {
    let (ext, res) = (&spec.ext, &spec.resources);
    let too_much = |(needs, has, word): (u64, u64, Name)| {
        (needs > has).then(|| blocked(word, Some(needs), Some(has)))
    };
    let egress = &ext.network_egress;
    let known_egress = matches!(egress, NetworkEgress::None | NetworkEgress::Direct);
    let pool = ext.workload_kind == WorkloadKind::WarmPoolSlot;
    let cash = matches!(funding, FundingTier::OnDemandCash { .. });
    let held = [
        (ext.isolation_tier == guard::ISOLATION, said::ISOLATION),
        // A list of addresses stands under an id this pack cannot read.
        (known_egress, said::EGRESS),
        // Modal may take any sandbox back, and sells none that it may not.
        (
            ext.preemptible != Preemptible::Required,
            said::INTERRUPTIBLE,
        ),
        (!pool && res.tools.is_empty(), said::UNSUPPORTED),
        (ext.arch != Arch::Aarch64 && ext.os != Os::Macos, said::ARCH),
        (IMAGES.contains(&ext.image.as_str()), said::IMAGE),
        (mounts_held(&ext.volume_mounts), said::MOUNT),
        // Nothing here proves that Modal stops before it bills money.
        (!cash, said::UNSUPPORTED),
        (*unit == wire::usd_micro(), said::UNPRICED),
        (ext.cold_start_ms_max.is_none(), said::NO_START_BOUND),
        (ext.run_ms > 0, said::BAD_FORM),
    ];
    let disk = res.disk_mib.saturating_add(ext.scratch_mib);
    let most = [
        (ext.run_ms, RUN_MS_MAX, said::DEADLINE),
        (res.threads.into(), VCPUS_MAX.into(), said::TOO_LARGE),
        (res.memory_mib, MEMORY_MIB_MAX, said::TOO_LARGE),
        (disk, DISK_MIB_MAX, said::TOO_LARGE),
    ];
    let not_held = held.into_iter().filter(|(held, _)| !held);
    let not_held = not_held.map(|(_, word)| blocked(word, None, None));
    not_held
        .chain(most.into_iter().filter_map(too_much))
        .collect()
}

/// Scratch volumes made with the box, each in a place of its own and with a bound on what is written to it, which the
/// control app holds it to. No other volume is known here by its id.
fn mounts_held(mounts: &[VolumeMount]) -> bool {
    let held = |(at, one): (usize, &VolumeMount)| {
        one.scratch
            && one.mode == MountMode::ReadWrite
            && wire::growth(one).is_some_and(|(_, bytes)| bytes > 0)
            && whole::guest_path(&one.target).is_some()
            && mounts[..at].iter().all(|other| {
                other.volume != one.volume && !whole::paths_overlap(&other.target, &one.target)
            })
    };
    mounts.iter().enumerate().all(held)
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

/// The bytes held for volumes that nobody confirmed, or why no more are made.
type Room = Result<Result<BTreeMap<String, u64>, Blocked>, Refusal>;

impl Entry<'_> {
    pub(super) fn quote(&self, ask: QuoteAsk) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        let mut denials = never(&ask.spec, &ask.unit, &ask.funding);
        let mut offers = Vec::new();
        if denials.is_empty() && !ask.region.is_empty() {
            denials.push(blocked(said::REGION, None, None));
        }
        if denials.is_empty() {
            match self.open(&bound)? {
                Ok((tariff, meter)) => {
                    match self.room(&bound, &meter, &ask.spec.ext.volume_mounts)? {
                        Ok(_) => (offers, denials) = offered(&ask, &tariff, self.cx.at),
                        Err(why) => denials.push(why),
                    }
                }
                Err(word) => denials.push(blocked(word, None, None)),
            }
        }
        offers.truncate(ask.offers_max as usize);
        say(&QuoteReply {
            v: V1,
            capabilities: caps(&bound),
            capacity: offers.iter().map(|one| one.capacity.clone()).collect(),
            offers,
            denials,
            as_of: self.cx.at,
        })
    }

    /// The prices and the meter of the workspace, when its own control app answers and Modal billed it nothing; or why
    /// nothing is made in it.
    pub(super) fn open(&self, bound: &Bound) -> Result<Result<(Tariff, Meter), Name>, Refusal> {
        if !self.is_ours(bound)? {
            return Ok(Err(words::WRONG_CONTROL_APP));
        }
        let far = self.read(bound, wire::request("GET", "/v1/tariff"))?;
        let tariff = wire::tariff_seen(&far).ok_or_else(|| unreadable("the tariff"))?;
        let (meter, _) = self.reading(bound, self.cx.at)?;
        if meter.billed > 0 {
            return Ok(Err(words::BILLED));
        }
        if meter.tariff != tariff.id || !guard::control_app_bounded(&tariff) {
            return Ok(Err(said::UNPRICED));
        }
        Ok(Ok((tariff, meter)))
    }

    /// The bytes that were asked for and are not confirmed yet, when the volumes of a workload fit under the cap beside
    /// them and all that stand.
    pub(super) fn room(&self, bound: &Bound, meter: &Meter, mounts: &[VolumeMount]) -> Room {
        if mounts.is_empty() {
            return Ok(Ok(BTreeMap::new()));
        }
        let pending = self.pending(bound, meter)?;
        let held = |one: &VolumeMount| {
            let name = wire::volume_name(&one.volume);
            pending.contains_key(&name) || meter.lists(&name)
        };
        if mounts.iter().any(held) {
            return Ok(Err(blocked(said::VOLUME_HELD, None, None)));
        }
        // A volume whose size nobody knows may be any.
        if !meter.whole {
            return Ok(Err(blocked(said::PARTIAL_READING, None, None)));
        }
        let peaks: Vec<u64> = meter.volumes.iter().map(|one| one.bytes).collect();
        let growths = mounts.iter().map(|one| wire::growth(one).map(|one| one.1));
        let growth = growths.collect::<Option<Vec<_>>>().and_then(money::sum);
        let waits = money::sum(pending.values().copied());
        let cap = bound.terms.volume_cap_bytes;
        let fits = growth.zip(waits).is_some_and(|(growth, waits)| {
            guard::volumes_fit(&peaks, waits, growth, guard::UNSEEN_MARGIN_BYTES, cap)
        });
        Ok(match fits {
            true => Ok(pending),
            false => Err(blocked(words::VOLUME_CAP, growth, Some(guard::cap(cap)))),
        })
    }

    /// The bytes held for volumes that nobody confirmed, by name: what the control app holds, and what this vault's own
    /// creates may still make. A create's are let go on the app's word alone: it made them, each under an id of Modal's,
    /// or it made none. One that it knows nothing of made none once it comes too late and no volume has the name.
    fn pending(&self, bound: &Bound, meter: &Meter) -> Result<BTreeMap<String, u64>, Refusal> {
        let mut pending = meter.pending.clone();
        for (_, _, row) in self.requests() {
            let none = row.made_none() || row.about.account() != bound.account;
            let create = row
                .about
                .create()
                .filter(|one| !none && !one.reserved.is_empty());
            let Some(create) = create else {
                continue;
            };
            let far = self.read(bound, wire::sandbox(&create.create_key))?;
            let listed = create.reserved.iter().any(|(name, _)| meter.lists(name));
            let late = create.accept_by < meter.as_of;
            let proved = match wire::made(&far) {
                Some(Made::Box(one)) => one.confirms(&create.reserved),
                Some(Made::Refused(_)) => true,
                Some(Made::Asked) => false,
                None => far.status == 404 && meter.whole && !listed && late,
            };
            for (name, bytes) in create.reserved.iter().filter(|_| !proved) {
                let held = pending.entry(name.clone()).or_default();
                *held = (*held).max(*bytes);
            }
        }
        Ok(pending)
    }
}

fn offered(ask: &QuoteAsk, tariff: &Tariff, now: Moment) -> (Vec<ComputeOffer>, Vec<Blocked>) {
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
        unit: wire::usd_micro(),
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
