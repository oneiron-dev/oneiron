//! What the Owner enrolled, and what the meters of the providers said. No row here says what is left of anything: a
//! bucket names a line of the core, and what can be drawn is worked out when it is asked ([`crate::ledger`]).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use forms_compute::rent::{FundReading, QuotaReading};
use forms_compute::{
    AttemptKey, CashRisk, DomainStatus, FillerTrust, FundingTier, MeterSource, NetworkEgress,
    OwnerAttests, PayerBinding, Revision, SettleBasis, Switch,
};
use serde::{Deserialize, Serialize};

/// One public account of a provider (`compute.account`, by provider and account). The handle of its login is in the
/// provider's own pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRow {
    pub provider: Name,
    /// The provider's exact declaration, as `kit::idem::provider_pin` names it.
    pub provider_pin: Id,
    pub account: Id,
    pub workspace: Id,
    pub project: Id,
    /// For people to read; no secret.
    pub label: String,
    /// Accounts that share one balance, one storage cap or one quota share the id of it.
    pub billing_domain: Id,
    pub storage_domain: Id,
    pub quota_domain: Id,
    pub provider_binding_commit: Id,
    pub trust: FillerTrust,
    pub data_classes: Vec<Name>,
    pub egress: Vec<NetworkEgress>,
    /// Empty: any.
    pub regions: Vec<String>,
    pub max_open: u32,
    /// Nothing but this vault uses the account.
    pub exclusive: bool,
    /// The ends the Owner allows beside one the provider enforces, by their place in `TerminationMode`.
    pub termination_optin: Vec<u8>,
    pub enabled_for_create: bool,
    pub epoch: u64,
}

/// The bounds a bucket is drawn under (`compute.policy`, by policy and epoch). Written once; only `enabled` is ever
/// turned off.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FundingPolicyRow {
    pub id: Id,
    pub epoch: u64,
    pub enabled: bool,
    pub cash_allowed: bool,
    pub cash_cap: u64,
    pub per_act_max: u64,
    /// `end_all_floor <= stop_new_floor`.
    pub stop_new_floor: u64,
    pub end_all_floor: u64,
    pub max_age_ms: u64,
    pub max_lag_ms: u64,
    pub margin_ms: u64,
    pub max_span_ms: u64,
    pub guard_interval_ms: u64,
    pub teardown_ms_max: u64,
    pub skew_ms: u64,
    pub max_idle_ms: u64,
    pub max_warm_idle: u32,
    pub volume_cap_bytes: u64,
    /// 0: a stale scratch volume is told and not deleted.
    pub stale_volume_ms: u64,
}

/// One tranche of credit in one period (`compute.bucket`, by bucket and period).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditBucketRow {
    pub bucket: Id,
    pub period: Id,
    pub place: Place,
    pub provider: Name,
    pub account: Id,
    pub billing_domain: Id,
    pub tier: FundingTier,
    /// The line that pays; absent for an owned machine alone. The tranches of one chain name one line.
    pub pay: Option<PayerBinding>,
    /// What the tranche opened with, as the provider or the Owner said it.
    pub granted: u64,
    pub attested_at: Moment,
    pub opens_at: Moment,
    pub closes_at: Moment,
    pub chain: Id,
    /// The place in the provider's own order of drawing, from 1.
    pub drain_order: u16,
    pub owner_pref: u16,
    pub meter: MeterSource,
    pub settle: SettleBasis,
    /// The class it may be spent on; [`super::stored::ANY_SKU`] for every one.
    pub sku_policy: Name,
    pub owner_attests: OwnerAttests,
    pub policy: Revision,
    pub account_rev: Revision,
    pub epoch: u64,
}

/// What one person, agent or role may draw with no further ask (`compute.draw_rule`, by place and subject).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawRuleRow {
    pub id: Id,
    pub place: Place,
    pub subject: Id,
    /// Buckets and chains of credit; never cash.
    pub buckets: Vec<Id>,
    pub per_act_max: u64,
    /// Empty: any.
    pub classes: Vec<String>,
    /// Empty: any.
    pub regions: Vec<String>,
    pub allow_owned: bool,
    pub expires: Moment,
    pub revoked: bool,
}

/// One whole reading of an account's meter (`compute.snapshot`, by billing domain and sequence), as the provider said
/// it. A later reading is another row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BucketSnapshotRow {
    pub billing_domain: Id,
    pub sequence: u64,
    pub provider: Name,
    pub account: Id,
    pub as_of: Moment,
    /// Every charge up to here is posted and final.
    pub through: Moment,
    pub ends_at: Option<Moment>,
    /// What the provider said of each tranche.
    pub observed: Vec<FundReading>,
    pub quota: Vec<QuotaReading>,
    pub vcpu_cap: Option<u32>,
    pub slots_cap: Option<u32>,
    pub cash: CashRisk,
    pub auto_top_up: Switch,
    pub whole: bool,
    pub flags: Vec<Name>,
    pub tariff: Id,
    pub source_evidence: Id,
}

/// How the reading of one account's meter goes (`compute.meter_fail`, by provider and account). Accounts of one balance
/// are told apart here: that one of them is read says nothing of what stands at another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterFailRow {
    pub provider: Name,
    pub account: Id,
    /// The last whole reading of this very account; no failure takes it away.
    pub read_at: Option<Moment>,
    /// When it was last tried.
    pub last_at: Moment,
    /// Since when it cannot be read, and why; `None`: the last try was whole.
    pub failing: Option<(Moment, Name)>,
}

/// What accounts share: a balance, a storage cap or a quota (`compute.domain`, by its id). An attempt that would draw
/// on it writes it, so that two never do at once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainRow {
    pub domain: Id,
    pub epoch: u64,
    /// The evidence of the last whole reading.
    pub latest_inventory: Id,
    pub locked_by: Option<AttemptKey>,
    pub status: DomainStatus,
}
