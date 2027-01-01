//! `compute.rent.quote`: the exact offers for a workload, each priced to its end, and why the others are none.

use super::{Entry, answer, unreadable};
use crate::wire::{self, Listed};
use crate::{PACK, declaration, guard, price};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Batch;
use forms_compute::kit::{idem, moment};
use forms_compute::names::words as said;
use forms_compute::rent::{Caps, ComputeOffer, QuoteAsk, QuoteReply};
use forms_compute::seen::Blocked;
use forms_compute::{
    Arch, Capacity, NetworkEgress, Os, Preemptible, TerminationMode, V1, WorkloadKind,
};

/// The longest run the service takes.
const RUN_MS_MAX: u64 = 86_400_000;

fn blocked(word: Name, needs: Option<u64>, has: Option<u64>) -> Blocked {
    Blocked {
        word,
        key: None,
        needs,
        has,
        clears_at: None,
    }
}

/// What the stand-in never has, whatever it lists.
fn never(ask: &QuoteAsk) -> Vec<Blocked> {
    let (ext, res) = (&ask.spec.ext, &ask.spec.resources);
    let no = |has_not: bool, word: Name| has_not.then(|| blocked(word, None, None));
    [
        no(ext.isolation_tier != guard::ISOLATION, said::ISOLATION),
        no(ext.network_egress != NetworkEgress::None, said::EGRESS),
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
        no(!ext.image.is_empty(), said::IMAGE),
        no(!ext.volume_mounts.is_empty(), said::MOUNT),
        no(
            !res.devices.is_empty() || !res.tools.is_empty(),
            said::UNSUPPORTED,
        ),
        no(ext.run_ms == 0, said::BAD_FORM),
        (ext.run_ms > RUN_MS_MAX)
            .then(|| blocked(said::DEADLINE, Some(ext.run_ms), Some(RUN_MS_MAX))),
    ]
    .into_iter()
    .flatten()
    .collect()
}

impl Entry<'_> {
    pub(super) fn quote(&self, ask: QuoteAsk) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        let mut denials = never(&ask);
        let mut offers = Vec::new();
        let mut as_of = self.cx.at;
        let mut capacity = Vec::new();
        if denials.is_empty() {
            let far = self.get(bound.with_login(wire::quote(&ask.class, &ask.region)))?;
            let listed = wire::listed(&far).ok_or_else(|| unreadable("the service's offers"))?;
            as_of = listed.as_of;
            for one in &listed.offers {
                match offer(&ask, one, as_of) {
                    Ok(offer) => {
                        capacity.push(offer.capacity.clone());
                        offers.push(offer);
                    }
                    Err(why) => denials.push(why),
                }
            }
            offers.truncate(ask.offers_max as usize);
        }
        let reply = QuoteReply {
            v: V1,
            capabilities: caps(),
            capacity,
            offers,
            denials,
            as_of,
        };
        answer(&reply, Batch::new())
    }
}

/// The exact offer of one listing, or what it lacks. The maximum holds the start, the run and the end, each in full.
fn offer(ask: &QuoteAsk, one: &Listed, as_of: Moment) -> Result<ComputeOffer, Blocked> {
    let (ext, res) = (&ask.spec.ext, &ask.spec.resources);
    let disk = res.disk_mib.saturating_add(ext.scratch_mib);
    let enough = [
        (u64::from(res.threads), u64::from(one.threads)),
        (res.memory_mib, one.memory_mib),
        (disk, one.disk_mib),
    ];
    if let Some((needs, has)) = enough.into_iter().find(|(needs, has)| needs > has) {
        return Err(blocked(said::TOO_LARGE, Some(needs), Some(has)));
    }
    let unpriced = || blocked(said::UNPRICED, None, None);
    let facts = price::facts(one, ext.run_ms, as_of).ok_or_else(unpriced)?;
    let maximum = price::maximum(&facts).ok_or_else(unpriced)?;
    let in_time = || {
        let span = price::span_ms(one, ext.run_ms)?;
        let latest = moment::before(ext.deadline, span)?.min(one.expires);
        let ends_at = moment::after(latest, span)?;
        (as_of < latest).then_some((latest, ends_at))
    };
    let (latest_accept, ends_at) =
        in_time().ok_or_else(|| blocked(said::DEADLINE, None, Some(ext.deadline.0)))?;
    Ok(ComputeOffer {
        v: V1,
        provider: PACK,
        provider_pin: idem::provider_pin(&declaration().pin()),
        account: ask.ctx.account,
        workspace: ask.ctx.workspace,
        project: ask.ctx.project,
        class: one.class.clone(),
        region: one.region.clone(),
        isolation: guard::ISOLATION,
        preemptible: false,
        egress: NetworkEgress::None,
        image: String::new(),
        capacity: Capacity {
            threads: one.threads,
            memory_mib: one.memory_mib,
            disk_mib: one.disk_mib,
            devices: Vec::new(),
            tools: Vec::new(),
            arch: Arch::X86_64,
            os: Os::Linux,
            empty: true,
        },
        unit: ask.unit.clone(),
        maximum,
        facts,
        funding: ask.funding.clone(),
        cash: one.cash,
        termination: TerminationMode::ProviderHardEnd { run_ms: ext.run_ms },
        settle: price::SETTLE,
        start_bound_ms: Some(one.startup_ms),
        quoted_at: as_of,
        expires: one.expires,
        latest_accept,
        ends_at,
        bucket: None,
        pay: None,
    })
}

fn caps() -> Caps {
    Caps {
        isolation: vec![guard::ISOLATION],
        egress: vec![NetworkEgress::None],
        workloads: vec![WorkloadKind::BatchJob, WorkloadKind::InteractiveSandbox],
        arch: vec![Arch::X86_64],
        os: vec![Os::Linux],
        devices: Vec::new(),
        regions: Vec::new(),
        termination: vec![TerminationMode::ProviderHardEnd { run_ms: RUN_MS_MAX }],
        settle: price::SETTLE,
        run_ms_max: RUN_MS_MAX,
        storage_cap_bytes: None,
        volumes: false,
        exec: true,
        warm_claim: false,
        snapshot: false,
    }
}
