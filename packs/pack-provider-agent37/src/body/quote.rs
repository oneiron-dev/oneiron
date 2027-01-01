//! `compute.rent.quote`: the exact offers for a workload, each priced to its end, and why the others are none.

use super::{Entry, say};
use crate::price::{self, Class, Size};
use crate::{PACK, declaration, guard, keys, wire};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use forms_compute::kit::{idem, moment};
use forms_compute::names::words as said;
use forms_compute::rent::{Caps, ComputeOffer, QuoteAsk, QuoteReply};
use forms_compute::seen::Blocked;
use forms_compute::{Arch, Capacity, CashRisk, NetworkEgress, Os, Preemptible, V1, WorkloadKind};

/// An offer stands for this long: the rates do not move in it, and the wallet may.
const STANDS_MS: u64 = 600_000;

fn short((word, needs, has): (Name, u64, u64)) -> Blocked {
    Blocked {
        needs: Some(needs),
        has: Some(has),
        ..no(word)
    }
}

fn no(word: Name) -> Blocked {
    Blocked {
        word,
        key: None,
        needs: None,
        has: None,
        clears_at: None,
    }
}

/// What this pack makes nothing for.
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
        (guard::is_cash(&ask.funding), said::UNSUPPORTED),
        (!res.devices.is_empty(), said::UNSUPPORTED),
        (
            !["", wire::REGION].contains(&ask.region.as_str()),
            said::REGION,
        ),
        (
            ext.preemptible == Preemptible::Required,
            said::INTERRUPTIBLE,
        ),
        (!ext.volume_mounts.is_empty(), said::MOUNT),
        (!guard::RUN_MS.contains(&ext.run_ms), said::DEADLINE),
    ];
    let has_not = has_not.into_iter().filter(|(has_not, _)| *has_not);
    has_not.map(|(_, word)| no(word)).collect()
}

impl Entry<'_> {
    /// The template an instance starts from, when the Owner set one.
    pub(super) fn template(&self) -> String {
        match self.cx.settings.get(&keys::TEMPLATE) {
            Some(Value::Text(template)) => template.clone(),
            _ => String::new(),
        }
    }

    pub(super) fn quote(&self, ask: QuoteAsk) -> Result<Answer, Refusal> {
        let (bound, _) = self.bound(&ask.ctx)?;
        let mut denials = never(&ask);
        let mut offers: Vec<ComputeOffer> = Vec::new();
        // What is denied whatever Agent37 says asks Agent37 nothing.
        if denials.is_empty() {
            let standing = self.standing(&bound)?;
            let size = Size::of(&ask.spec);
            denials.extend(standing.flags.iter().cloned().map(no));
            denials.extend(standing.fits(&size).err().map(short));
            if denials.is_empty() {
                let (template, cash) = (self.template(), standing.cash);
                let asked = |one: &Class| ask.class.is_empty() || ask.class == one.name();
                for class in Class::ALL.into_iter().filter(asked) {
                    let offer = offer(&ask, (class, size), &template, cash, self.cx.at);
                    match offer.map(|one| (standing.covers(one.maximum), one)) {
                        Ok((Ok(()), offer)) => offers.push(offer),
                        Ok((Err(why), _)) => denials.push(short(why)),
                        Err(why) => denials.push(why),
                    }
                }
            }
            offers.sort_by_key(|one| one.maximum);
            offers.truncate(ask.offers_max as usize);
        }
        say(&QuoteReply {
            v: V1,
            capabilities: caps(),
            capacity: offers.iter().map(|one| one.capacity.clone()).collect(),
            offers,
            denials,
            as_of: self.cx.at,
        })
    }
}

/// The exact offer of one type. Its maximum and its last moment both hold the start, the run, and the time a box that nobody
/// ends takes to end.
fn offer(
    ask: &QuoteAsk,
    (class, size): (Class, Size),
    template: &str,
    cash: CashRisk,
    now: Moment,
) -> Result<ComputeOffer, Blocked> {
    let (ext, stands) = (&ask.spec.ext, guard::stands(ask.spec.ext.run_ms));
    let priced = price::facts(&size, class, &ask.unit, stands);
    let (facts, maximum) = priced.ok_or_else(|| no(said::UNPRICED))?;
    let in_time = || {
        let span = stands.whole_ms()?;
        let expires = moment::after(now, STANDS_MS)?;
        let latest = moment::before(ext.deadline, span)?.min(expires);
        (now < latest).then_some((expires, latest, moment::after(latest, span)?))
    };
    let (expires, latest_accept, ends_at) = in_time().ok_or_else(|| no(said::DEADLINE))?;
    Ok(ComputeOffer {
        v: V1,
        provider: PACK,
        provider_pin: idem::provider_pin(&declaration().pin()),
        account: ask.ctx.account,
        workspace: ask.ctx.workspace,
        project: ask.ctx.project,
        class: class.name().into(),
        region: wire::REGION.into(),
        isolation: guard::ISOLATION,
        preemptible: false,
        egress: NetworkEgress::Direct,
        image: template.to_owned(),
        capacity: capacity(size),
        unit: ask.unit.clone(),
        maximum,
        facts,
        funding: ask.funding.clone(),
        cash,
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

fn capacity(size: Size) -> Capacity {
    Capacity {
        threads: size.cpu,
        memory_mib: size.memory_gb.saturating_mul(1_024),
        disk_mib: size.disk_gb.saturating_mul(1_024),
        devices: Vec::new(),
        tools: Vec::new(),
        arch: Arch::X86_64,
        os: Os::Linux,
        empty: true,
    }
}

fn caps() -> Caps {
    Caps {
        isolation: vec![guard::ISOLATION],
        egress: vec![NetworkEgress::Direct],
        workloads: vec![WorkloadKind::BatchJob, WorkloadKind::InteractiveSandbox],
        arch: vec![Arch::X86_64],
        os: vec![Os::Linux],
        devices: Vec::new(),
        regions: vec![wire::REGION.into()],
        termination: vec![guard::TERMINATION],
        settle: price::SETTLE,
        run_ms_max: *guard::RUN_MS.end(),
        storage_cap_bytes: None,
        volumes: false,
        exec: false,
        warm_claim: false,
        snapshot: false,
    }
}
