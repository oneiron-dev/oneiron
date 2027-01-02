//! `compute.rent.quote`: the exact offers for a workload, each priced to its end, and why the others are none.

use super::{Entry, say};
use crate::price::{self, Listed};
use crate::{PACK, declaration, guard, keys, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use forms_compute::kit::{idem, moment};
use forms_compute::names::words as said;
use forms_compute::rent::{Caps, ComputeOffer, QuoteAsk, QuoteReply};
use forms_compute::seen::Blocked;
use forms_compute::{
    Arch, Capacity, CashRisk, DeviceClaim, DeviceSlot, NetworkEgress, Os, Preemptible,
    TerminationMode, V1, WorkloadKind,
};
use std::collections::BTreeSet;

/// An offer stands for this long: the price list does not move in it, and what the account owes may.
const STANDS_MS: u64 = 600_000;

fn no(word: Name) -> Blocked {
    let (key, needs, has, clears_at) = (None, None, None, None);
    Blocked {
        word,
        key,
        needs,
        has,
        clears_at,
    }
}

/// What this pack makes no machine for, whatever is listed.
fn never(ask: &QuoteAsk) -> Vec<Blocked> {
    let (ext, res) = (&ask.spec.ext, &ask.spec.resources);
    let warm = ext.workload_kind == WorkloadKind::WarmPoolSlot;
    let other_system = ext.arch == Arch::Aarch64 || ext.os == Os::Macos;
    let has_not = [
        (ext.isolation_tier != guard::ISOLATION, said::ISOLATION),
        (ext.network_egress != NetworkEgress::Direct, said::EGRESS),
        (warm || !res.tools.is_empty(), said::UNSUPPORTED),
        (other_system, said::ARCH),
        (!ext.image.is_empty(), said::IMAGE),
        (!ext.volume_mounts.is_empty(), said::MOUNT),
        (!guard::runs(ext.run_ms), said::DEADLINE),
    ];
    let has_not = has_not.into_iter().filter(|(has_not, _)| *has_not);
    has_not.map(|(_, word)| no(word)).collect()
}

impl Entry<'_> {
    /// The image a machine boots, when the Owner set one.
    pub(super) fn boot_image(&self) -> Option<String> {
        match self.cx.settings.get(&keys::BOOT_IMAGE) {
            Some(Value::Text(image)) if !image.is_empty() => Some(image.clone()),
            _ => None,
        }
    }

    pub(super) fn listed(&self) -> Vec<Listed> {
        price::listed(self.cx.settings.get(&keys::CLASSES))
    }

    pub(super) fn quote(&self, ask: QuoteAsk) -> Result<Answer, Refusal> {
        let (bound, _) = self.bound(&ask.ctx)?;
        let trial = guard::on_trial(&bound.row.sku_policy, &ask.funding);
        let mut denials = never(&ask);
        if trial && guard::trial_never_pays(&ask) {
            denials.push(no(words::SKU_NOT_COVERED));
        }
        let image = self.boot_image();
        if image.is_none() {
            denials.push(Blocked {
                key: Some(keys::BOOT_IMAGE),
                ..no(words::NO_BOOT_IMAGE)
            });
        }
        let (image, listed) = (image.unwrap_or_default(), self.listed());
        let mut offers: Vec<ComputeOffer> = Vec::new();
        // What is denied whatever Google says asks Google nothing.
        if denials.is_empty() {
            let standing = self.standing(&bound)?;
            let asked_for = |one: &&Listed| {
                (ask.class.is_empty() || ask.class == one.class)
                    && (ask.region.is_empty() || ask.region == one.region)
            };
            if let Some(word) = standing.flags.first() {
                denials.push(no(word.clone()));
            } else {
                for one in listed.iter().filter(asked_for) {
                    match offer(&ask, one, trial, &image, self.cx.at) {
                        Ok(offer) => offers.push(offer),
                        Err(why) => denials.push(why),
                    }
                }
                if offers.is_empty() && denials.is_empty() {
                    denials.push(no(said::REGION));
                }
            }
            offers.sort_by(|a, b| (a.maximum, &a.class).cmp(&(b.maximum, &b.class)));
            offers.truncate(ask.offers_max as usize);
        }
        say(&QuoteReply {
            v: V1,
            capabilities: caps(&listed),
            capacity: offers.iter().map(|one| one.capacity.clone()).collect(),
            offers,
            denials,
            as_of: self.cx.at,
        })
    }
}

/// The exact offer of one class, or what it lacks. The maximum holds the start, the run and the end, each in full.
fn offer(
    ask: &QuoteAsk,
    one: &Listed,
    trial: bool,
    image: &str,
    now: Moment,
) -> Result<ComputeOffer, Blocked> {
    let (ext, res) = (&ask.spec.ext, &ask.spec.resources);
    if trial && !guard::trial_pays(one) {
        return Err(no(words::SKU_NOT_COVERED));
    }
    let unwanted = [Preemptible::Required, Preemptible::Forbidden];
    if ext.preemptible == unwanted[usize::from(one.spot())] {
        return Err(no(said::INTERRUPTIBLE));
    }
    let claims = &res.devices;
    let of_kind = |claim: &DeviceClaim| {
        Some(&claim.kind) == one.device_kind.as_ref() && claim.features.is_empty()
    };
    if !claims.iter().all(of_kind) {
        return Err(no(said::UNSUPPORTED));
    }
    let count: u64 = claims.iter().map(|claim| u64::from(claim.count)).sum();
    let memory = claims.iter().map(|claim| claim.memory_mib).max();
    let disk = res.disk_mib.saturating_add(ext.scratch_mib);
    let enough = [
        (u64::from(res.threads), u64::from(one.threads)),
        (res.memory_mib, one.memory_mib),
        (disk, one.disk_mib()),
        (count, u64::from(one.devices)),
        (memory.unwrap_or(0), one.device_memory_mib),
    ];
    if let Some((needs, has)) = enough.into_iter().find(|(needs, has)| needs > has) {
        return Err(Blocked {
            needs: Some(needs),
            has: Some(has),
            ..no(said::TOO_LARGE)
        });
    }
    let unpriced = || no(said::UNPRICED);
    let (facts, maximum) = price::facts(one, &ask.unit, ext.run_ms).ok_or_else(unpriced)?;
    let in_time = || {
        let span = price::span_ms(one, ext.run_ms)?;
        let expires = moment::after(now, STANDS_MS)?;
        let latest = moment::before(ext.deadline, span)?.min(expires);
        let ends_at = moment::after(latest, span)?;
        (now < latest).then_some((expires, latest, ends_at))
    };
    let (expires, latest_accept, ends_at) = in_time().ok_or_else(|| no(said::DEADLINE))?;
    let offer = ComputeOffer {
        v: V1,
        provider: PACK,
        provider_pin: idem::provider_pin(&declaration().pin()),
        account: ask.ctx.account,
        workspace: ask.ctx.workspace,
        project: ask.ctx.project,
        class: one.class.clone(),
        region: one.region.clone(),
        isolation: guard::ISOLATION,
        preemptible: one.spot(),
        egress: NetworkEgress::Direct,
        image: image.to_owned(),
        capacity: capacity(one),
        unit: ask.unit.clone(),
        maximum,
        facts,
        funding: ask.funding.clone(),
        // No answer of Google's says what is charged once the credit ends, nor that it has not ended.
        cash: CashRisk::Unknown,
        termination: TerminationMode::ProviderHardEnd { run_ms: ext.run_ms },
        settle: price::SETTLE,
        start_bound_ms: Some(one.startup_ms),
        quoted_at: now,
        expires,
        latest_accept,
        ends_at,
        bucket: None,
        pay: None,
    };
    Ok(offer)
}

fn capacity(one: &Listed) -> Capacity {
    let slot = |kind: &Name, at: u32| DeviceSlot {
        id: format!("{kind}-{at}"),
        kind: kind.clone(),
        features: Vec::new(),
        memory_mib: one.device_memory_mib,
        free_mib: one.device_memory_mib,
        shareable: false,
        held_alone: false,
        sharers: 0,
    };
    let slots = |kind| (0..one.devices).map(move |at| slot(kind, at));
    Capacity {
        threads: one.threads,
        memory_mib: one.memory_mib,
        disk_mib: one.disk_mib(),
        devices: one.device_kind.iter().flat_map(slots).collect(),
        tools: Vec::new(),
        arch: Arch::X86_64,
        os: Os::Linux,
        empty: true,
    }
}

fn caps(listed: &[Listed]) -> Caps {
    let devices: BTreeSet<Name> = listed
        .iter()
        .flat_map(|one| one.device_kind.clone())
        .collect();
    let regions: BTreeSet<String> = listed.iter().map(|one| one.region.clone()).collect();
    let run_ms_max = *guard::RUN_MS.end();
    Caps {
        isolation: vec![guard::ISOLATION],
        egress: vec![NetworkEgress::Direct],
        workloads: vec![WorkloadKind::BatchJob, WorkloadKind::InteractiveSandbox],
        arch: vec![Arch::X86_64],
        os: vec![Os::Linux],
        devices: devices.into_iter().collect(),
        regions: regions.into_iter().collect(),
        termination: vec![TerminationMode::ProviderHardEnd { run_ms: run_ms_max }],
        settle: price::SETTLE,
        run_ms_max,
        storage_cap_bytes: None,
        volumes: false,
        exec: false,
        warm_claim: false,
        snapshot: false,
    }
}
