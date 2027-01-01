//! `compute.rent.quote`: the exact offer in each region for a workload, priced to its end, and why the others are none.

use super::{Entry, answer, unreadable};
use crate::price::{self, Size};
use crate::wire::{self, Limit, RegionLimits};
use crate::{PACK, declaration, guard, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Batch;
use forms_compute::kit::{idem, moment};
use forms_compute::names::{unit, words as said};
use forms_compute::rent::{Caps, ComputeOffer, QuoteAsk, QuoteReply, RequestCtx};
use forms_compute::seen::Blocked;
use forms_compute::{
    Arch, BillUnit, BillUnitClass, Capacity, CashRisk, ComputeSpec, FundingTier, NetworkEgress, Os,
    Preemptible, V1, WorkloadKind,
};

/// The longest run an offer is made for.
const RUN_MS_MAX: u64 = 86_400_000;
/// How long an offer stands: the limits it was made under move with every other box.
const STANDS_MS: u64 = 600_000;
/// The image keys this pack maps, and the snapshot each starts from. Empty: Daytona's own.
const IMAGES: [(&str, &str); 2] = [("", ""), ("rust-1.93", "oneiron-rust-1.93")];

/// What a key must be allowed to do before anything is offered under it.
const MAKES: &str = "write:sandboxes";
const DELETES: &str = "delete:sandboxes";
pub(super) const READS_LIMITS: &str = "read:limits";

pub(super) fn snapshot(image: &str) -> Option<&'static str> {
    let known = IMAGES.iter().find(|(key, _)| *key == image);
    known.map(|(_, snapshot)| *snapshot)
}

fn blocked(word: Name, needs: Option<u64>, has: Option<u64>) -> Blocked {
    Blocked {
        word,
        key: None,
        needs,
        has,
        clears_at: None,
    }
}

pub(super) fn dollars() -> BillUnit {
    BillUnit {
        class: BillUnitClass::Credit,
        name: unit::USD_MICRO,
    }
}

/// What no box here ever has.
pub(super) fn never(spec: &ComputeSpec, unit: &BillUnit, funding: &FundingTier) -> Vec<Blocked> {
    let (ext, res) = (&spec.ext, &spec.resources);
    let no = |has_not: bool, word: Name| has_not.then(|| blocked(word, None, None));
    let over = |needs: u64, has: u64| {
        (needs > has).then(|| blocked(said::DEADLINE, Some(needs), Some(has)))
    };
    [
        no(ext.isolation_tier != guard::ISOLATION, said::ISOLATION),
        // A box reaches everything or nothing: no list and no relay is held here.
        no(
            !matches!(
                ext.network_egress,
                NetworkEgress::None | NetworkEgress::Direct
            ),
            said::EGRESS,
        ),
        no(
            ext.preemptible == Preemptible::Required,
            said::INTERRUPTIBLE,
        ),
        no(
            ext.workload_kind == WorkloadKind::WarmPoolSlot,
            said::UNSUPPORTED,
        ),
        no(ext.arch == Arch::Aarch64, said::ARCH),
        no(ext.os == Os::Macos, said::ARCH),
        no(snapshot(&ext.image).is_none(), said::IMAGE),
        no(!ext.volume_mounts.is_empty(), said::MOUNT),
        no(
            !res.devices.is_empty() || !res.tools.is_empty(),
            said::UNSUPPORTED,
        ),
        // No hard end, so no cash: the box ends by being idle.
        no(
            matches!(funding, FundingTier::OnDemandCash { .. }),
            said::UNSUPPORTED,
        ),
        no(*unit != dollars(), said::UNPRICED),
        no(ext.cold_start_ms_max.is_some(), said::NO_START_BOUND),
        no(ext.run_ms == 0, said::BAD_FORM),
        over(ext.run_ms, RUN_MS_MAX),
        // Nothing is kept here for longer than its disk is paid for.
        over(ext.keep_ms, guard::DELETED_WITHIN_MS),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The least box that holds the workload: whole vCPUs and whole GiB, one of each at the least.
pub(super) fn size_of(spec: &ComputeSpec) -> Size {
    let gib = |mib: u64| mib.div_ceil(1_024).max(1);
    let (res, scratch) = (&spec.resources, spec.ext.scratch_mib);
    Size {
        cpu: res.threads.max(1),
        memory_gib: gib(res.memory_mib),
        disk_gib: gib(res.disk_mib.saturating_add(scratch)),
    }
}

/// Why no box of this size stands in the region now.
pub(super) fn no_room(size: Size, region: &RegionLimits) -> Option<Blocked> {
    let parts = [
        (u64::from(size.cpu), &region.cpu),
        (size.memory_gib, &region.memory),
        (size.disk_gib, &region.disk),
    ];
    let over = |word: Name, has: fn(&Limit) -> u64| {
        let short = parts.iter().find(|(needs, limit)| *needs > has(limit));
        short.map(|(needs, limit)| blocked(word, Some(*needs), Some(has(limit))))
    };
    over(said::TOO_LARGE, |limit| limit.one_box)
        .or_else(|| over(said::QUOTA_EXHAUSTED, Limit::free))
}

impl Entry<'_> {
    pub(super) fn quote(&self, ask: QuoteAsk) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        let mut denials = never(&ask.spec, &ask.unit, &ask.funding);
        let mut offers = Vec::new();
        if denials.is_empty() {
            match self.room(&bound)? {
                Ok(regions) => {
                    let asked = |region: &&RegionLimits| {
                        (ask.region.is_empty() || ask.region == region.region)
                            && (ask.class.is_empty() || ask.class == region.class)
                    };
                    for region in regions.iter().filter(asked) {
                        let size = size_of(&ask.spec);
                        let at = (&*region.region, &*region.class);
                        let made = || offer(&ask.ctx, &ask.spec, at, &ask.funding, self.cx.at);
                        match no_room(size, region).map_or_else(made, Err) {
                            Ok(offer) => offers.push(offer),
                            Err(why) => denials.push(why),
                        }
                    }
                    if offers.is_empty() && denials.is_empty() {
                        denials.push(blocked(said::REGION, None, None));
                    }
                }
                Err(word) => denials.push(blocked(word, None, None)),
            }
            offers.truncate(ask.offers_max as usize);
        }
        let reply = QuoteReply {
            v: V1,
            capabilities: caps(),
            capacity: offers.iter().map(|one| one.capacity.clone()).collect(),
            offers,
            denials,
            as_of: self.cx.at,
        };
        answer(&reply, Batch::new())
    }

    /// The limits of each region, or why nothing is made under this key.
    pub(super) fn room(
        &self,
        bound: &super::account::Bound,
    ) -> Result<Result<Vec<RegionLimits>, Name>, Refusal> {
        let key = self.key_of(bound)?;
        if !key.may(MAKES) || !key.may(DELETES) {
            return Ok(Err(words::KEY_TOO_WEAK));
        }
        if !key.may(READS_LIMITS) {
            return Ok(Err(words::QUOTA_UNKNOWN));
        }
        let far = self.read(bound, wire::limits(&bound.organization))?;
        let regions = wire::limits_seen(&far);
        regions
            .map(Ok)
            .ok_or_else(|| unreadable("Daytona's limits"))
    }
}

/// The one offer of a workload in a region and a class at a moment: the same things always make the same offer, so a
/// create is checked against it whole.
pub(super) fn offer(
    ctx: &RequestCtx,
    spec: &ComputeSpec,
    (region, class): (&str, &str),
    funding: &FundingTier,
    now: Moment,
) -> Result<ComputeOffer, Blocked> {
    let (ext, size) = (&spec.ext, size_of(spec));
    let unpriced = || blocked(said::UNPRICED, None, None);
    let facts = price::facts(size, ext.run_ms, now).ok_or_else(unpriced)?;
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
    Ok(ComputeOffer {
        v: V1,
        provider: PACK,
        provider_pin: idem::provider_pin(&declaration().pin()),
        account: ctx.account,
        workspace: ctx.workspace,
        project: ctx.project,
        class: class.into(),
        region: region.into(),
        isolation: guard::ISOLATION,
        preemptible: false,
        egress: ext.network_egress.clone(),
        image: ext.image.clone(),
        capacity: Capacity {
            threads: size.cpu,
            memory_mib: size.memory_gib.saturating_mul(1_024),
            disk_mib: size.disk_gib.saturating_mul(1_024),
            devices: Vec::new(),
            tools: Vec::new(),
            arch: Arch::X86_64,
            os: Os::Linux,
            empty: true,
        },
        unit: dollars(),
        maximum,
        facts,
        funding: funding.clone(),
        // No answer of Daytona says whether a card stands behind the credit.
        cash: CashRisk::Unknown,
        termination: guard::TERMINATION,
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

fn caps() -> Caps {
    Caps {
        isolation: vec![guard::ISOLATION],
        egress: vec![NetworkEgress::None, NetworkEgress::Direct],
        workloads: vec![WorkloadKind::BatchJob, WorkloadKind::InteractiveSandbox],
        arch: vec![Arch::X86_64],
        os: vec![Os::Linux],
        devices: Vec::new(),
        regions: Vec::new(),
        termination: vec![guard::TERMINATION],
        settle: price::SETTLE,
        run_ms_max: RUN_MS_MAX,
        storage_cap_bytes: None,
        volumes: false,
        // No command is run until its output can be read back (`exec.rs`).
        exec: false,
        warm_claim: false,
        snapshot: false,
    }
}
