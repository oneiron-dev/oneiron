//! Made-up rows and offers, and the numbers the generated cases lean to.

use crate::forms::rent::{ComputeOffer, FundReading, OfferFacts, QuotaReading};
use crate::forms::stored::{self, ANY_SKU};
use crate::forms::*;
use crate::names::{data, provider, unit};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use proofs_host::models::id;
use proptest::prelude::*;

pub const NOW: Moment = Moment(1_000_000_000);
pub const HOUR: u64 = 3_600_000;

/// The number, its two neighbours, something small, and now and then anything at all.
pub fn near(x: u64) -> impl Strategy<Value = u64> {
    prop_oneof![
        3 => Just(x.saturating_sub(1)),
        3 => Just(x),
        3 => Just(x.saturating_add(1)),
        2 => 0u64..=20,
        2 => 0u64..=1_000,
        1 => any::<u64>(),
        1 => Just(u64::MAX),
    ]
}

pub fn credit() -> BillUnit {
    BillUnit {
        class: BillUnitClass::Credit,
        name: unit::USD_MICRO,
    }
}

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub fn promo(ends: Moment) -> FundingTier {
    FundingTier::PromoGrant {
        expires_at: ends,
        sku_policy: ANY_SKU,
    }
}

pub fn policy() -> FundingPolicyRow {
    FundingPolicyRow {
        id: id("policy"),
        epoch: 1,
        enabled: true,
        cash_allowed: false,
        cash_cap: 0,
        per_act_max: u64::MAX,
        stop_new_floor: 100,
        end_all_floor: 50,
        max_age_ms: 900_000,
        max_lag_ms: 900_000,
        margin_ms: HOUR,
        max_span_ms: 24 * HOUR,
        guard_interval_ms: 30_000,
        teardown_ms_max: 60_000,
        skew_ms: 1_000,
        max_idle_ms: 900_000,
        max_warm_idle: 0,
        volume_cap_bytes: 1 << 40,
        stale_volume_ms: 0,
    }
}

pub fn bucket(name: &str, order: u16, ends: Moment) -> CreditBucketRow {
    let revision = |row| Revision {
        row,
        version: id("version"),
    };
    CreditBucketRow {
        bucket: id(name),
        period: id("period"),
        place: home(),
        provider: provider::STANDIN,
        account: id("acct-promo"),
        billing_domain: id("billing"),
        tier: promo(ends),
        pay: Some(PayerBinding {
            line: id("line"),
            unit: credit(),
            payer: id("payer"),
            issuer: id("issuer"),
            generation: 1,
        }),
        granted: 1_000,
        attested_at: Moment(0),
        opens_at: Moment(0),
        closes_at: ends,
        chain: id("chain"),
        drain_order: order,
        owner_pref: 0,
        meter: MeterSource::Live,
        settle: SettleBasis::PerEffectPosting,
        sku_policy: ANY_SKU,
        owner_attests: OwnerAttests {
            no_card_on_file: true,
            auto_top_up_off: true,
            billing_stop_proved: true,
        },
        policy: revision(stored::policy(&id("policy"), 1)),
        account_rev: revision(stored::account(&provider::STANDIN, &id("acct-promo"))),
        epoch: 1,
    }
}

/// A whole reading taken now, of these tranches.
pub fn reading(remaining: &[u64]) -> BucketSnapshotRow {
    let fund = |(order, remaining): (u16, &u64)| FundReading {
        tranche: format!("t{order}"),
        unit: credit(),
        granted: None,
        remaining: Some(*remaining),
        drain_order: order,
        ends_at: None,
    };
    BucketSnapshotRow {
        billing_domain: id("billing"),
        sequence: 1,
        provider: provider::STANDIN,
        account: id("acct-promo"),
        as_of: NOW,
        through: NOW,
        ends_at: None,
        observed: (1u16..).zip(remaining).map(fund).collect(),
        quota: vec![QuotaReading {
            name: core_pack_api::base::register::Name::new("provider.standin.quota.vcpus"),
            used: 0,
            limit: 8,
        }],
        vcpu_cap: None,
        slots_cap: None,
        cash: CashRisk::Impossible,
        auto_top_up: Switch::Off,
        whole: true,
        flags: Vec::new(),
        tariff: id("tariff"),
        source_evidence: id("evidence"),
    }
}

pub fn capacity() -> Capacity {
    Capacity {
        threads: 4,
        memory_mib: 8_192,
        disk_mib: 20_480,
        devices: Vec::new(),
        tools: Vec::new(),
        arch: Arch::X86_64,
        os: Os::Linux,
        empty: true,
    }
}

pub fn spec() -> ComputeSpec {
    ComputeSpec {
        resources: Request {
            threads: 2,
            memory_mib: 2_048,
            disk_mib: 4_096,
            ..Request::default()
        },
        ext: SpecExt {
            isolation_tier: IsolationTier::MicroVm,
            preemptible: Preemptible::Forbidden,
            cold_start_ms_max: None,
            network_egress: NetworkEgress::None,
            workload_kind: WorkloadKind::BatchJob,
            arch: Arch::X86_64,
            os: Os::Linux,
            image: String::new(),
            volume_mounts: Vec::new(),
            scratch_mib: 1_024,
            data_class: data::PUBLIC,
            run_ms: 600_000,
            keep_ms: 0,
            ready_by: None,
            deadline: Moment(NOW.0 + 10 * HOUR),
        },
    }
}

pub fn offer(maximum: u64) -> ComputeOffer {
    ComputeOffer {
        v: V1,
        provider: provider::STANDIN,
        provider_pin: id("pin"),
        account: id("acct-promo"),
        workspace: id("ws-a"),
        project: id("example-project-1"),
        class: "small".into(),
        region: "here".into(),
        isolation: IsolationTier::MicroVm,
        preemptible: false,
        egress: NetworkEgress::None,
        image: String::new(),
        capacity: capacity(),
        unit: credit(),
        maximum,
        facts: OfferFacts {
            run_max: maximum,
            startup_max: 0,
            storage_max: 0,
            teardown_max: 0,
            peak_per_hour: 0,
            rounding_ms: 1_000,
            least_billed_ms: 0,
            vcpus: 2,
            slots: 1,
            tariff: id("tariff"),
            tariff_as_of: NOW,
        },
        funding: promo(Moment(NOW.0 + 720 * HOUR)),
        cash: CashRisk::Impossible,
        termination: TerminationMode::ProviderHardEnd { run_ms: 600_000 },
        settle: SettleBasis::PerEffectPosting,
        start_bound_ms: Some(30_000),
        quoted_at: NOW,
        expires: Moment(NOW.0 + HOUR),
        latest_accept: Moment(NOW.0 + HOUR - 660_000),
        ends_at: Moment(NOW.0 + HOUR),
        bucket: None,
        pay: None,
    }
}

pub fn ids(prefix: &str, n: u8) -> Id {
    id(&format!("{prefix}-{n}"))
}

pub fn account() -> AccountRow {
    AccountRow {
        provider: provider::STANDIN,
        provider_pin: id("pin"),
        account: id("acct-promo"),
        workspace: id("ws-a"),
        project: id("example-project-1"),
        label: "ws-a".into(),
        billing_domain: id("billing"),
        storage_domain: id("storage"),
        quota_domain: id("quota"),
        provider_binding_commit: id("binding"),
        trust: FillerTrust::Linked,
        data_classes: vec![data::PUBLIC],
        egress: vec![NetworkEgress::None],
        regions: Vec::new(),
        max_open: 4,
        exclusive: true,
        termination_optin: Vec::new(),
        enabled_for_create: true,
        epoch: 1,
    }
}
