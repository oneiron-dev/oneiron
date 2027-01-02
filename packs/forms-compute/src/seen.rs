//! The inputs and the answers of the scheduler's own verbs: what may be asked of it, what it chose and why, what each
//! account has left, and what stands at each provider. A figure here was worked out for the answer, from the lines of
//! the core and the providers' readings; no row keeps one.

use crate::rent::{ComputeOffer, RentState, ResourceRef};
use crate::{
    AttemptKey, AttemptPhase, BillUnit, CashRisk, ComputeSpec, DenialAt, DomainStatus, FillerTrust,
    FundingTier, IsolationTier, Limits, MeterSource, NetworkEgress, OrderClass, OwnerAttests,
    PayerBinding, Revision, SettleBasis, Switch, versioned,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

// ---- The plan ----

/// Where a workload would run, asked without placing anything.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputeAsk {
    pub v: u16,
    pub spec: ComputeSpec,
    pub workload_pin: Option<Id>,
    pub limits: Limits,
    pub class: OrderClass,
    pub draw_rule: Option<Id>,
    pub funding: FundingView,
}

/// Cash is shown on request and, without one, when nothing else fits. It is chosen in neither case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FundingView {
    NonCash,
    ShowCash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub v: u16,
    pub at: Moment,
    /// `None`: nothing that costs no cash fits now.
    pub pick: Option<Pick>,
    /// Every candidate, the best first, then the blocked ones.
    pub candidates: Vec<Candidate>,
    pub why: Vec<Why>,
    pub cash: Vec<CashOption>,
    /// The earliest moment something free could fit.
    pub free_by: Option<Moment>,
    /// More candidates stand than were listed.
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub key: RankKey,
    pub take: Take,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Take {
    /// An owned machine, and the devices of it.
    Local {
        machine: Id,
        devices: Vec<String>,
    },
    Remote {
        offer: Box<ComputeOffer>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub provider: Name,
    pub account: Id,
    pub class: String,
    pub region: String,
    pub funding: FundingTier,
    pub unit: Option<BillUnit>,
    pub maximum: u64,
    /// `None` while anything blocks it.
    pub key: Option<RankKey>,
    pub blocked: Vec<Blocked>,
}

/// The place of a candidate in the one order of all of them: compared field by field, from the first. No two
/// candidates have one key (the offer's digest is last), amounts are compared only within one unit, and nothing here
/// is a weight.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RankKey {
    /// 0: free credit that ends inside the Owner's burn window, when one is set. 1: an owned machine. 2: a grant's
    /// pool. 3: monthly and promotional credit. 4: prepaid credit. Cash has no band.
    pub band: u8,
    /// Bands 0 and 3: the end of the tranche the draw would reach; the last moment there is for any other band.
    pub burn_by_ms: u64,
    pub owner_pref: u16,
    /// For an interactive ask, its start in steps of five seconds, rounded up; else 0.
    pub interactive_start_step: u32,
    /// 1 where an ask that allows an interruption is offered one.
    pub interruption_penalty: u8,
    /// The proved bound from the yes to ready; the last moment there is when nobody proved one.
    pub ready_bound_ms: u64,
    pub provider: Name,
    pub billing_domain: Id,
    pub account: Id,
    pub workspace: Id,
    pub project: Id,
    pub chain: Id,
    pub marginal_bucket: Id,
    pub period: Id,
    pub unit_class_tag: u8,
    pub unit_name: Name,
    pub maximum: u64,
    pub leftover_above_floor: u64,
    pub region: String,
    pub class: String,
    pub machine_or_slot: Id,
    pub sorted_device_ids: Vec<String>,
    pub offer_digest: Id,
}

/// The first part of the key in which the pick and one other differ.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Why {
    pub kind: WhyKind,
    /// The other, by its offer; `None` for a reason that is about no other.
    pub over: Option<Id>,
    pub picked: u64,
    pub other: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhyKind {
    OwnedFits,
    NoOwnedFit,
    BurnWindow,
    Tier,
    BurnsFirst,
    OwnerPref,
    StartsSooner,
    NotInterruptible,
    CheaperSameUnit,
    Tie,
}

/// One reason a candidate cannot be taken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocked {
    /// One of [`crate::names::words`], or a word of the provider's pack.
    pub word: Name,
    /// The Setting key that would let it through, when the reason is one.
    pub key: Option<Name>,
    /// What it needs, and what there is.
    pub needs: Option<u64>,
    pub has: Option<u64>,
    pub clears_at: Option<Moment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashOption {
    pub offer: ComputeOffer,
    pub offer_digest: Id,
    /// What the line's cap leaves, when the caller may see it.
    pub cap_left: Option<u64>,
    pub blocked: Vec<Blocked>,
}

// ---- Cash: asked, explained, and paid by the Owner himself ----

/// The ask for one exact offer that costs cash. It holds no money and calls no provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashRequest {
    pub v: u16,
    pub key: AttemptKey,
    pub round: u32,
    pub offer: ComputeOffer,
    pub effect: Id,
    pub owner: Id,
    pub permit_rev: Revision,
    /// The Owner's signed limit it is asked under.
    pub auth_rev: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashExplainArgs {
    pub v: u16,
    pub key: AttemptKey,
    pub round: u32,
}

/// What the Owner reads before he answers: made from the held request and from nothing said beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskExplained {
    pub v: u16,
    pub requester: Id,
    pub purpose: String,
    pub spec: ComputeSpec,
    pub offer: ComputeOffer,
    pub offer_digest: Id,
    pub filler: FillerTrust,
    pub cap_left: Option<u64>,
    /// Each owned machine and each bucket of credit, with what blocks it.
    pub why_not_free: Vec<Candidate>,
    pub free_by: Option<Moment>,
    /// The provider still offers exactly this.
    pub still_exact: bool,
}

/// The paid act of an attempt, from credit or from a pool's seconds. The verb says the unit; the amount and the line
/// are in the frame around these arguments, and the permit's row holds the offer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentCreditArgs {
    pub v: u16,
    pub key: AttemptKey,
    pub round: u32,
    pub effect: Id,
    pub offer_digest: Id,
    pub permit_rev: Revision,
}

/// As [`RentCreditArgs`], from cash: it uses up the Owner's one yes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentCashArgs {
    pub v: u16,
    pub key: AttemptKey,
    pub round: u32,
    pub effect: Id,
    pub offer_digest: Id,
    pub permit_rev: Revision,
    pub yes_rev: Revision,
}

// ---- Orders and leases ----

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderSubmitArgs {
    pub v: u16,
    /// The caller's own key: the same key is the same order.
    pub order_key: Vec<u8>,
    pub workload_pin: Id,
    pub spec: ComputeSpec,
    pub limits: Limits,
    pub class: OrderClass,
    pub draw_rule: Id,
    pub purpose: String,
    pub output_to: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderCancelArgs {
    pub v: u16,
    pub order: Id,
    pub why: Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderStatusArgs {
    pub v: u16,
    pub order: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderStatusSeen {
    pub v: u16,
    pub key: AttemptKey,
    pub round: u32,
    pub phase: AttemptPhase,
    pub blocked: Vec<Blocked>,
    pub denied: Vec<DenialAt>,
    /// The order placed on an owned machine, when that is where it runs.
    pub gpu_order: Option<Id>,
    pub lease: Option<Id>,
    pub free_by: Option<Moment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseRefArgs {
    pub v: u16,
    pub lease: Id,
}

/// The input of `compute.lease.done` and of its undo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseDoneArgs {
    pub v: u16,
    pub lease: Id,
    /// The state the caller saw: a lease used since is not ended.
    pub lease_rev: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseReleaseArgs {
    pub v: u16,
    pub lease: Id,
    pub lease_rev: Revision,
    pub why: Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseExecArgs {
    pub v: u16,
    pub lease: Id,
    pub lease_rev: Revision,
    pub exec_id: Id,
    pub command: Vec<String>,
    pub cwd: String,
    pub timeout_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecReadArgs {
    pub v: u16,
    pub lease: Id,
    pub exec_id: Id,
    pub from: u64,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeasesAsk {
    pub v: u16,
    pub provider: Option<Name>,
    pub open_only: bool,
    /// The last lease of the page before.
    pub after: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseSeen {
    pub v: u16,
    pub lease: Id,
    pub lease_rev: Revision,
    pub key: AttemptKey,
    pub provider: Name,
    pub account: Id,
    pub class: String,
    pub region: String,
    pub isolation: IsolationTier,
    pub phase: AttemptPhase,
    pub state: RentState,
    pub unit: BillUnit,
    pub maximum: u64,
    pub started_at: Option<Moment>,
    pub stop_by: Moment,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeasesSeen {
    pub v: u16,
    pub leases: Vec<LeaseSeen>,
    pub more: bool,
}

// ---- Accounts, buckets and policies ----

/// One public account of a provider, as the Owner enrols it. The handle of its login stays with the provider's pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountBindArgs {
    pub v: u16,
    pub provider: Name,
    pub provider_pin: Id,
    pub account: Id,
    pub workspace: Id,
    pub project: Id,
    pub label: String,
    /// Accounts that share one balance, one storage cap or one quota share the id of it.
    pub billing_domain: Id,
    pub storage_domain: Id,
    pub quota_domain: Id,
    pub provider_binding_commit: Id,
    pub trust: FillerTrust,
    pub data_classes: Vec<Name>,
    pub egress: Vec<NetworkEgress>,
    pub regions: Vec<String>,
    pub max_open: u32,
    pub exclusive: bool,
    /// The ends the Owner allows beside one the provider enforces, by their place in [`crate::TerminationMode`].
    pub termination_optin: Vec<u8>,
    pub enabled_for_create: bool,
    /// The row as the Owner saw it; `None`: there is none yet.
    pub expected: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BucketEnrollArgs {
    pub v: u16,
    pub bucket: Id,
    pub period: Id,
    pub provider: Name,
    pub account: Id,
    pub billing_domain: Id,
    pub funding: FundingTier,
    /// Absent for an owned machine alone.
    pub pay: Option<PayerBinding>,
    pub granted: u64,
    pub opens_at: Moment,
    pub closes_at: Moment,
    pub chain: Id,
    pub drain_order: u16,
    pub owner_pref: u16,
    pub meter: MeterSource,
    pub settle: SettleBasis,
    pub sku_policy: Name,
    pub owner_attests: OwnerAttests,
    pub policy: Revision,
    pub account_rev: Revision,
    pub expected: Option<Id>,
}

/// The bounds a bucket is drawn under. A change is a new epoch: an offer names the one it was made under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyPutArgs {
    pub v: u16,
    pub policy: Id,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyRevokeArgs {
    pub v: u16,
    pub policy: Id,
    pub policy_rev: Revision,
}

/// What one agent, member or role may draw with no further ask. It names buckets of credit, never cash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawRulePutArgs {
    pub v: u16,
    pub rule: Id,
    pub subject: Id,
    pub buckets: Vec<Id>,
    pub per_act_max: u64,
    pub classes: Vec<String>,
    pub regions: Vec<String>,
    pub allow_owned: bool,
    pub expires: Moment,
    pub revoked: bool,
    pub expected: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderDrainArgs {
    pub v: u16,
    pub provider: Name,
}

/// A volume with no other copy of what is on it, let go by the Owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeDestroyArgs {
    pub v: u16,
    pub storage_domain: Id,
    pub resource: ResourceRef,
    pub volume_rev: Revision,
}

/// A thing at a provider under the vault's tag that no row of ours knows, let go by the Owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnknownLetGoArgs {
    pub v: u16,
    pub resource: ResourceRef,
    pub unknown_rev: Revision,
}

/// What a write of the scheduler answers: what it was about, and where that stands. Ids and words alone: the Gate
/// keeps a write's answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    pub v: u16,
    pub about: Id,
    pub word: Name,
}

/// What one pass of a job did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassSeen {
    pub v: u16,
    pub looked_at: u32,
    pub moved: u32,
    /// What could not be read or moved, each with its word.
    pub missed: Vec<(Id, Name)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditsAsk {
    pub v: u16,
    pub provider: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditsSeen {
    pub v: u16,
    pub at: Moment,
    pub buckets: Vec<BucketLine>,
    pub accounts: Vec<AccountLine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BucketLine {
    pub bucket: Id,
    pub period: Id,
    pub provider: Name,
    pub account: Id,
    pub funding: FundingTier,
    pub unit: Option<BillUnit>,
    pub granted: u64,
    /// What a new act could draw now; `None`: the caller is not shown it, or nobody can say.
    pub free_now: Option<u64>,
    pub stop_new_floor: u64,
    pub end_all_floor: u64,
    pub burn_by: Option<Moment>,
    pub status: DomainStatus,
    pub cash: CashRisk,
    pub auto_top_up: Switch,
    /// The reading it rests on: when it was taken, and up to when its charges are final.
    pub as_of: Option<Moment>,
    pub through: Option<Moment>,
    pub blocked: Vec<Blocked>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountLine {
    pub provider: Name,
    pub account: Id,
    pub label: String,
    pub enabled_for_create: bool,
    pub open: u32,
    pub max_open: u32,
    pub read_at: Option<Moment>,
    pub failing_since: Option<Moment>,
    pub word: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumesAsk {
    pub v: u16,
    pub storage_domain: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumesSeen {
    pub v: u16,
    pub volumes: Vec<VolumeLine>,
    /// Every incarnation counted at its peak, the pending ones too.
    pub counted_bytes: u64,
    pub cap_bytes: u64,
    /// A listing of every domain was whole.
    pub whole: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeLine {
    pub storage_domain: Id,
    pub resource: ResourceRef,
    pub volume_rev: Revision,
    pub peak_bytes: u64,
    pub mounted: Option<bool>,
    pub scratch: bool,
    pub last_used_at: Option<Moment>,
    /// When it is deleted by itself; `None`: never.
    pub reaped_at: Option<Moment>,
    /// A word when something is wrong with it (`compute.unknown_resource`, `compute.volume_over_cap`).
    pub word: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvidersSeen {
    pub v: u16,
    pub providers: Vec<ProviderLine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderLine {
    pub provider: Name,
    /// The Setting `compute.providers.allowed` names it.
    pub allowed: bool,
    pub accounts: u32,
    pub open_leases: u32,
    pub volumes: u32,
    pub unknown: u32,
    /// Nothing of it stands: it can be uninstalled.
    pub drained: bool,
}

/// What the Owner would have to do to use an account: drafted, and none of it done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupAsk {
    pub v: u16,
    pub provider: Name,
    pub label: String,
    pub funding: FundingTier,
    pub unit: BillUnit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupDraft {
    pub v: u16,
    pub steps: Vec<SetupStep>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupStep {
    /// The verb the Owner calls himself.
    pub verb: Name,
    pub why: String,
    /// The fields it fills in, by name; a secret is named as missing and never carried.
    pub fields: Vec<(String, String)>,
}

versioned!(
    ComputeAsk,
    Plan,
    CashRequest,
    CashExplainArgs,
    AskExplained,
    RentCreditArgs,
    RentCashArgs,
    OrderSubmitArgs,
    OrderCancelArgs,
    OrderStatusArgs,
    OrderStatusSeen,
    LeaseRefArgs,
    LeaseDoneArgs,
    LeaseReleaseArgs,
    LeaseExecArgs,
    ExecReadArgs,
    LeasesAsk,
    LeaseSeen,
    LeasesSeen,
    AccountBindArgs,
    BucketEnrollArgs,
    PolicyPutArgs,
    PolicyRevokeArgs,
    DrawRulePutArgs,
    ProviderDrainArgs,
    VolumeDestroyArgs,
    UnknownLetGoArgs,
    Written,
    PassSeen,
    CreditsAsk,
    CreditsSeen,
    VolumesAsk,
    VolumesSeen,
    ProvidersSeen,
    SetupAsk,
    SetupDraft,
);
